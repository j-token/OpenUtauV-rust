//! `DiffSingerSpeakerEmbedManager.cs`: speaker embeddings mixed per phone or per frame from the
//! subbank suffixes and the voice color curves.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use once_cell::sync::OnceCell;
use openutau_core::ustx::USubbank;
use openutau_render::RenderPhrase;

use crate::config::DsConfig;
use crate::tensor::NamedTensor;
use crate::utils;

pub struct SpeakerEmbedManager {
    hidden_size: usize,
    has_speakers: bool,
    speakers: Vec<String>,
    root_path: PathBuf,
    /// One embedding of `hidden_size` values per speaker.
    embeds: OnceCell<Vec<Vec<f32>>>,
}

impl SpeakerEmbedManager {
    pub fn new(config: &DsConfig, root_path: &Path) -> SpeakerEmbedManager {
        SpeakerEmbedManager {
            hidden_size: config.hidden_size.max(0) as usize,
            has_speakers: config.speakers.is_some(),
            speakers: config.speakers.clone().unwrap_or_default(),
            root_path: root_path.to_path_buf(),
            embeds: OnceCell::new(),
        }
    }

    /// `<speaker>.emb`: `hidden_size` little-endian floats.
    fn load_speaker_embed(&self, speaker: &str) -> anyhow::Result<Vec<f32>> {
        let path = self.root_path.join(format!("{speaker}.emb"));
        if !path.is_file() {
            bail!("Speaker embed file {} not found", path.display());
        }
        let bytes = std::fs::read(&path).with_context(|| format!("Failed to read {}", path.display()))?;
        let expected_length = self.hidden_size * 4;
        if bytes.len() != expected_length {
            bail!(
                "Speaker embed file {} has invalid length: expected {expected_length} bytes ({} floats), got {} bytes. Check that the embed matches the hidden_size in {}.",
                path.display(),
                self.hidden_size,
                bytes.len(),
                self.root_path.join("dsconfig.yaml").display()
            );
        }
        Ok(bytes[..self.hidden_size * 4].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
    }

    fn speaker_embeds(&self) -> anyhow::Result<&Vec<Vec<f32>>> {
        self.embeds.get_or_try_init(|| self.speakers.iter().map(|speaker| self.load_speaker_embed(speaker)).collect())
    }

    /// The speaker named by a subbank suffix: an exact match, else the speaker whose trailing path
    /// segments are the suffix's, else (with a warning) the first speaker.
    pub fn speaker_index_by_suffix(&self, suffix: &str) -> anyhow::Result<usize> {
        // Without speakers or a suffix there is no speaker to resolve; the first is the only choice.
        if !self.has_speakers || suffix.is_empty() {
            return Ok(0);
        }
        if let Some(index) = self.speakers.iter().position(|s| s == suffix) {
            return Ok(index);
        }
        let suffix_segments: Vec<&str> = suffix.split(['\\', '/']).collect();
        let by_segments = self.speakers.iter().position(|speaker| {
            let speaker_segments: Vec<&str> = speaker.split(['\\', '/']).collect();
            suffix_segments.len() <= speaker_segments.len()
                && speaker_segments[speaker_segments.len() - suffix_segments.len()..] == suffix_segments[..]
        });
        if let Some(index) = by_segments {
            return Ok(index);
        }
        if self.speakers.is_empty() {
            bail!("Subbanks are defined in character.yaml but \"speakers\" is empty in dsconfig.yaml.");
        }
        log::warn!(
            "Speaker suffix \"{suffix}\" not found in dsConfig.speakers, falling back to first speaker. Candidates: {}.",
            self.speakers.join(",")
        );
        Ok(0)
    }

    /// `[1, phones, hidden_size]`, for the duration model.
    pub fn phrase_speaker_embed_by_phone(&self, name: &str, speaker_by_phone: &[String]) -> anyhow::Result<NamedTensor> {
        let mut mix = vec![vec![0f32; self.speakers.len()]; speaker_by_phone.len()];
        for (phone, suffix) in speaker_by_phone.iter().enumerate() {
            mix[phone][self.speaker_index_by_suffix(suffix)?] = 1.0;
        }
        self.embed(name, &mix)
    }

    /// `[1, frames, hidden_size]`: each frame starts from the speaker of its phone and moves
    /// toward each voice color's speaker by that curve's amount, which may exceed 100%.
    #[allow(clippy::too_many_arguments)]
    pub fn phrase_speaker_embed_by_frame(
        &self,
        phrase: &RenderPhrase,
        subbanks: &[std::sync::Arc<USubbank>],
        durations: &[i32],
        frame_ms: f32,
        total_frames: usize,
        head_frames: usize,
        tail_frames: usize,
    ) -> anyhow::Result<NamedTensor> {
        let segments = utils::padded_segments(phrase, frame_ms as f64, head_frames, tail_frames);
        let mut default_speaker_by_frame = Vec::with_capacity(total_frames);
        let mut current_speaker = self.speaker_index_by_suffix(&phrase.phones[0].suffix)?;
        for (segment, &duration) in segments.iter().zip(durations) {
            if let Some(phone_index) = segment.phone_index {
                current_speaker = self.speaker_index_by_suffix(&phrase.phones[phone_index].suffix)?;
            }
            default_speaker_by_frame.extend(std::iter::repeat(current_speaker).take(duration.max(0) as usize));
        }

        let mut mix = vec![vec![0f32; self.speakers.len()]; total_frames];
        for (abbr, curve) in phrase.curves.iter() {
            let Some(subbank) = utils::voice_color_subbank(abbr) else {
                continue;
            };
            let Some(subbank) = usize::try_from(subbank).ok().and_then(|i| subbanks.get(i)) else {
                continue;
            };
            let speaker = self.speaker_index_by_suffix(&subbank.suffix)?;
            // C# multiplies the double by `0.01f`.
            let weights = utils::sample_curve(phrase, Some(curve), 0.0, frame_ms as f64, total_frames, head_frames, tail_frames, |x| {
                x * 0.01f32 as f64
            });
            for (frame, weight) in weights.into_iter().enumerate() {
                mix[frame][speaker] += weight as f32;
            }
        }
        let values = mix_speaker_embeds(&mix, &default_speaker_by_frame, self.speaker_embeds()?, self.hidden_size);
        Ok(NamedTensor::float("spk_embed", &[1, total_frames as i64, self.hidden_size as i64], values))
    }

    fn embed(&self, name: &str, mix: &[Vec<f32>]) -> anyhow::Result<NamedTensor> {
        let embeds = self.speaker_embeds()?;
        let mut values = Vec::with_capacity(mix.len() * self.hidden_size);
        for weights in mix {
            for h in 0..self.hidden_size {
                let mut value = 0f32;
                for (speaker, &weight) in weights.iter().enumerate() {
                    value += weight * embeds[speaker][h];
                }
                values.push(value);
            }
        }
        Ok(NamedTensor::float(name, &[1, mix.len() as i64, self.hidden_size as i64], values))
    }
}

/// `MixSpeakerEmbeds`: per frame, the default speaker's embedding plus each other speaker's
/// amount of its difference from it.
pub fn mix_speaker_embeds(amounts: &[Vec<f32>], default_speaker_by_frame: &[usize], embeds: &[Vec<f32>], hidden_size: usize) -> Vec<f32> {
    let mut result = Vec::with_capacity(amounts.len() * hidden_size);
    for (frame, frame_amounts) in amounts.iter().enumerate() {
        let default_speaker = default_speaker_by_frame[frame];
        let origin = &embeds[default_speaker];
        let start = result.len();
        result.extend_from_slice(&origin[..hidden_size]);
        let dest = &mut result[start..];
        for (speaker, &amount) in frame_amounts.iter().enumerate() {
            if speaker == default_speaker || amount.abs() < 1e-8 {
                continue;
            }
            for ((d, t), o) in dest.iter_mut().zip(&embeds[speaker]).zip(origin) {
                *d += amount * (t - o);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_colors_move_from_the_phone_speaker_and_may_overshoot() {
        let embeds = vec![vec![0.0, 10.0], vec![2.0, 10.0]];
        let amounts = vec![vec![0.0, 0.5], vec![0.0, 1.5], vec![0.7, 0.0]];

        assert_eq!(mix_speaker_embeds(&amounts, &[0, 0, 0], &embeds, 2), vec![1.0, 10.0, 3.0, 10.0, 0.0, 10.0]);
    }

    #[test]
    fn an_empty_suffix_or_missing_speakers_resolve_to_the_first_speaker() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(manager(&["a", "b"], dir.path()).speaker_index_by_suffix("").unwrap(), 0);
        let no_speakers = SpeakerEmbedManager::new(&DsConfig::default(), dir.path());
        assert_eq!(no_speakers.speaker_index_by_suffix("x").unwrap(), 0);
    }

    #[test]
    fn a_long_embedding_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.emb"), [1f32, 2.0, 3.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();

        let error = manager(&["a"], dir.path()).phrase_speaker_embed_by_phone("spk_embed", &["a".into()]).unwrap_err();
        assert!(error.to_string().contains("has invalid length: expected 8 bytes (2 floats), got 12 bytes"));
    }

    fn manager(speakers: &[&str], dir: &Path) -> SpeakerEmbedManager {
        let config = DsConfig { hidden_size: 2, speakers: Some(speakers.iter().map(|s| s.to_string()).collect()), ..DsConfig::default() };
        SpeakerEmbedManager::new(&config, dir)
    }

    #[test]
    fn suffixes_match_exactly_then_by_trailing_path_segments() {
        let dir = tempfile::tempdir().unwrap();
        let speakers = manager(&["embeds/alto", "embeds/soft/alto", "tenor"], dir.path());

        assert_eq!(speakers.speaker_index_by_suffix("tenor").unwrap(), 2);
        assert_eq!(speakers.speaker_index_by_suffix("soft/alto").unwrap(), 1);
        assert_eq!(speakers.speaker_index_by_suffix("soft\\alto").unwrap(), 1);
        assert_eq!(speakers.speaker_index_by_suffix("alto").unwrap(), 0);
        assert_eq!(speakers.speaker_index_by_suffix("bass").unwrap(), 0);
    }

    #[test]
    fn an_unknown_suffix_without_speakers_is_an_error() {
        let dir = tempfile::tempdir().unwrap();

        assert!(manager(&[], dir.path()).speaker_index_by_suffix("a").is_err());
    }

    #[test]
    fn phones_take_the_embedding_of_their_speaker() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.emb"), [1f32, 2.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        std::fs::write(dir.path().join("b.emb"), [3f32, 4.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        let speakers = manager(&["a", "b"], dir.path());

        let tensor = speakers.phrase_speaker_embed_by_phone("spk_embed", &["b".into(), "a".into()]).unwrap();

        assert_eq!(tensor.shape, vec![1, 2, 2]);
        assert_eq!(tensor.as_float().unwrap(), &[3.0, 4.0, 1.0, 2.0]);
    }

    #[test]
    fn a_short_embedding_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.emb"), 1f32.to_le_bytes()).unwrap();

        assert!(manager(&["a"], dir.path()).phrase_speaker_embed_by_phone("spk_embed", &["a".into()]).is_err());
    }
}
