//! `CoeiroinkRenderer`: the style's ONNX models sing the phrase's moras at their timing, and the
//! pc-nsf-hifigan vocoder revoices the result at the editor pitch.

use openutau_audio::format::{get_mono_samples, open_file, write_mono16_wav};
use openutau_core::ustx::{abbr, Singer, SingerRef, UExpressionDescriptor, UPhoneme, URenderSettings, USingerType};
use openutau_core::util::music_math;
use openutau_core::util::path_manager::PathManager;
use openutau_ml::hifisampler::mel::{log_compress, MelSpectrogram};
use openutau_ml::pc_nsf_hifigan::PcNsfHifigan;
use openutau_render::renderer::MessageCustomizableError;
use openutau_render::renderers::apply_dynamics;
use openutau_render::{RenderContext, RenderPhrase, RenderResult, Renderer};
use parking_lot::Mutex;
use xxhash_rust::xxh64::xxh64;

use crate::kana::{self, CoeiroinkMora, GEMINATE};
use crate::mel_warp;
use crate::model::{CoeiroinkModel, ModelNotFound, FLOW_NOISE_SCALE};
use crate::singer::CoeiroinkSinger;
use crate::timeline::{self, CoeiroinkSyllable, TokenPlan, TokenRole};

/// C# `Renderers.COEIROINK`.
pub const COEIROINK: &str = "COEIROINK";
pub const HEAD_MS: f64 = 160.0;
pub const TAIL_MS: f64 = 120.0;
const OUTPUT_SAMPLE_RATE: i32 = 44100;
const CURVE_INTERVAL: i32 = 5;
const CACHE_VERSION: i32 = 6;
const SUPPORTED_EXPRESSIONS: [&str; 4] = [abbr::DYN, abbr::PITD, abbr::CLR, abbr::GENC];
const VOICED_CONSONANTS: [&str; 17] = ["m", "n", "ny", "my", "r", "ry", "y", "w", "g", "gy", "z", "j", "d", "dy", "b", "by", "v"];

static RENDER_LOCK: Mutex<()> = Mutex::new(());

pub struct CoeiroinkRenderer;

fn coeiroink_singer(phrase: &RenderPhrase) -> Option<&CoeiroinkSinger> {
    phrase.singer.as_ref()?.as_any().downcast_ref::<CoeiroinkSinger>()
}

/// A phone of the phrase as `BuildSyllables` reads it.
pub struct SyllablePhone<'a> {
    pub phoneme: &'a str,
    pub position_ms: f64,
    pub end_ms: f64,
    pub tone: i32,
    pub note_index: Option<usize>,
}

/// `BuildSyllables`: one syllable per mora, a separate consonant phone joined to the vowel after it.
pub fn build_syllables(phones: &[SyllablePhone]) -> Vec<CoeiroinkSyllable> {
    let mut syllables = Vec::new();
    let mut pending_consonant: Option<String> = None;
    let mut pending_consonant_ms = 0.0;
    let mut pending_pause = false;
    let mut p = 0;
    while p < phones.len() {
        let phone = &phones[p];
        p += 1;
        if kana::is_rest(phone.phoneme) {
            pending_pause = !syllables.is_empty();
            pending_consonant = None;
            continue;
        }
        if kana::is_consonant_token(phone.phoneme) {
            pending_consonant = Some(phone.phoneme.trim().to_string());
            pending_consonant_ms = phone.end_ms - phone.position_ms;
            continue;
        }
        let Some(moras) = kana::try_parse(phone.phoneme) else {
            log::warn!("Skipped an unrecognized COEIROINK phoneme \"{}\"", phone.phoneme);
            continue;
        };
        let joined_vowel = phones.get(p).filter(|next| {
            moras.len() == 1
                && moras[0].consonant.is_some()
                && !moras[0].is_geminate()
                && next.note_index == phone.note_index
                && kana::try_parse(next.phoneme).is_some_and(|v| v.len() == 1 && v[0].consonant.is_none() && v[0].vowel == moras[0].vowel)
        });
        if let Some(vowel) = joined_vowel {
            syllables.push(CoeiroinkSyllable {
                mora: moras[0].clone(),
                start_ms: vowel.position_ms,
                end_ms: vowel.end_ms,
                tone: vowel.tone,
                consonant_ms: Some(vowel.position_ms - phone.position_ms),
                pause_before: pending_pause,
            });
            p += 1;
            pending_consonant = None;
            pending_pause = false;
            continue;
        }
        let step = (phone.end_ms - phone.position_ms) / moras.len() as f64;
        for (i, mora) in moras.into_iter().enumerate() {
            let mut mora = mora;
            let mut consonant_ms = None;
            if i == 0 && mora.consonant.is_none() && !mora.is_geminate() {
                if let Some(consonant) = &pending_consonant {
                    mora = CoeiroinkMora::new(Some(consonant), &mora.vowel);
                    consonant_ms = Some(pending_consonant_ms);
                }
            }
            syllables.push(CoeiroinkSyllable {
                mora,
                start_ms: phone.position_ms + step * i as f64,
                end_ms: phone.position_ms + step * (i + 1) as f64,
                tone: phone.tone,
                consonant_ms,
                pause_before: pending_pause && i == 0,
            });
        }
        pending_consonant = None;
        pending_pause = false;
    }
    syllables
}

/// `Seed`: the token ids' hash, as a non-negative int.
pub fn seed(ids: &[i64]) -> i32 {
    let bytes: Vec<u8> = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
    (xxh64(&bytes, 0) & 0x7fff_ffff) as i32
}

/// `VoicedMask`: sung vowels and voiced consonants, per output frame.
pub fn voiced_mask(plan: &TokenPlan, frames: &[i32]) -> Vec<bool> {
    let mut mask = Vec::with_capacity(frames.iter().sum::<i32>().max(0) as usize);
    for (i, &count) in frames.iter().enumerate() {
        let voiced = match plan.roles[i] {
            TokenRole::Vowel => plan.tokens[i] != GEMINATE,
            TokenRole::Consonant => VOICED_CONSONANTS.contains(&plan.tokens[i].as_str()),
            _ => false,
        };
        mask.extend(std::iter::repeat_n(voiced, count.max(0) as usize));
    }
    mask
}

/// `SampleCurve`: the 5-tick curve at the given frame positions, `default_value` without a curve.
pub fn sample_curve(phrase: &RenderPhrase, curve: Option<&[f32]>, default_value: f64, start_ms: f64, frame_ms: f64, positions: &[f64], convert: impl Fn(f64) -> f64) -> Vec<f64> {
    let Some(curve) = curve.filter(|c| !c.is_empty()) else {
        return vec![default_value; positions.len()];
    };
    let origin = phrase.position - phrase.leading;
    positions
        .iter()
        .map(|&position| {
            let ticks = phrase.time_axis.ms_pos_to_tick_pos(start_ms + position * frame_ms) - origin;
            let index = (ticks / CURVE_INTERVAL).clamp(0, curve.len() as i32 - 1);
            convert(curve[index as usize] as f64)
        })
        .collect()
}

fn no_styles() -> anyhow::Error {
    MessageCustomizableError::new("The COEIROINK voicebank has no styles.", "metas.json has no styles.", None).into()
}

impl CoeiroinkRenderer {
    fn synthesize(&self, phrase: &RenderPhrase, context: &RenderContext) -> anyhow::Result<Option<Vec<f32>>> {
        let Some(singer) = coeiroink_singer(phrase).filter(|_| !phrase.phones.is_empty()) else {
            return Ok(None);
        };
        singer.ensure_loaded();
        let style = singer.get_style(Some(&phrase.phones[0].suffix)).ok_or_else(no_styles)?;
        let model = CoeiroinkModel::get(&style).map_err(|e| match e.downcast_ref::<ModelNotFound>() {
            Some(not_found) => {
                MessageCustomizableError::new("COEIROINK ONNX models were not found. Export them with the exporter tool.", not_found.0.clone(), Some(not_found.0.clone()))
                    .into()
            }
            None => e,
        })?;

        let phones: Vec<SyllablePhone> = phrase
            .phones
            .iter()
            .map(|p| SyllablePhone { phoneme: &p.phoneme, position_ms: p.position_ms, end_ms: p.end_ms, tone: p.tone, note_index: p.note_index })
            .collect();
        let syllables = build_syllables(&phones);
        if syllables.is_empty() {
            let length = ((HEAD_MS + phrase.duration_ms + TAIL_MS) * OUTPUT_SAMPLE_RATE as f64 / 1000.0).ceil() as usize;
            return Ok(Some(vec![0.0; length]));
        }
        let mut plan = timeline::build_plan(&syllables, true);
        if model.try_encode(&plan.tokens).is_none() {
            plan = timeline::build_plan(&syllables, false);
        }
        let Some(ids) = model.try_encode(&plan.tokens) else {
            let mut missing: Vec<&str> = Vec::new();
            for token in plan.tokens.iter().filter(|t| !model.token_ids.contains_key(*t)) {
                if !missing.contains(&token.as_str()) {
                    missing.push(token);
                }
            }
            let missing = missing.join(" ");
            return Err(MessageCustomizableError::new(format!("The COEIROINK model does not know the tokens: {missing}"), format!("Unsupported tokens: {missing}"), None).into());
        };
        let seed = seed(&ids);
        let predicted = model.predict_durations(&ids, seed)?;
        if context.cancellation.is_cancelled() {
            return Ok(None);
        }
        anyhow::ensure!(predicted.len() >= plan.tokens.len(), "Index was outside the bounds of the array.");
        let start_ms = phrase.position_ms - HEAD_MS;
        let frame_ms = model.config.frame_ms();
        let frames = timeline::allocate(&plan, &syllables, &predicted, start_ms, frame_ms);
        let model_frames = timeline::model_frames(&plan, &frames);
        let mut wave = model.synthesize(&ids, &model_frames, seed, FLOW_NOISE_SCALE)?;
        let kept = plan.phrase_token_count;
        let hop = (frame_ms * OUTPUT_SAMPLE_RATE as f64 / 1000.0).round_ties_even() as usize;
        wave.truncate(model_frames[..kept].iter().sum::<i32>().max(0) as usize * hop);
        if context.cancellation.is_cancelled() {
            return Ok(None);
        }
        self.vocode(phrase, &wave, start_ms, frame_ms, &plan, &model_frames[..kept], &frames[..kept]).map(Some)
    }

    #[allow(clippy::too_many_arguments)]
    fn vocode(&self, phrase: &RenderPhrase, wave: &[f32], start_ms: f64, frame_ms: f64, plan: &TokenPlan, model_frames: &[i32], output_frames: &[i32]) -> anyhow::Result<Vec<f32>> {
        let vocoder = PcNsfHifigan::instance()?;
        let config = &vocoder.config;
        if config.sample_rate != OUTPUT_SAMPLE_RATE || (config.hop_size as f64 - frame_ms * OUTPUT_SAMPLE_RATE as f64 / 1000.0).abs() > 0.5 {
            return Err(MessageCustomizableError::new(
                "The vocoder must be 44.1 kHz with hop size 512.",
                format!("Vocoder {} is {} Hz with hop {}.", config.name, config.sample_rate, config.hop_size),
                None,
            )
            .into());
        }
        let hop = config.hop_size.max(1) as usize;
        let model_count = MelSpectrogram::frame_count(wave.len(), hop);
        let model_positions = mel_warp::output_positions(model_frames, output_frames);
        let positions = &model_positions[..model_count.min(model_positions.len())];
        let gender = sample_curve(phrase, phrase.gender.as_deref().map(Vec::as_slice), 0.0, start_ms, frame_ms, positions, |x| -0.12 * x.clamp(-100.0, 100.0));
        let analyzer = MelSpectrogram {
            sample_rate: config.sample_rate,
            nfft: config.fft_size as usize,
            win_size: config.win_size as usize,
            hop_length: hop,
            fmin: config.mel_fmin,
            fmax: config.mel_fmax,
            n_mels: config.num_mel_bins as usize,
        };
        let mut mel = analyzer.compute_per_frame(wave, &gender)?;
        log_compress(&mut mel);
        let warped = mel_warp::warp(&mel, model_frames, output_frames, &timeline::sustain_mask(plan))?;
        let frames = warped.len();
        let output_positions: Vec<f64> = (0..frames).map(|i| i as f64).collect();
        let mut f0 = sample_curve(phrase, Some(&phrase.pitches), 0.0, start_ms, frame_ms, &output_positions, |x| music_math::tone_to_freq(x * 0.01));
        let voiced = voiced_mask(plan, output_frames);
        for (i, f0) in f0.iter_mut().enumerate() {
            if !voiced.get(i).copied().unwrap_or(false) {
                *f0 = 0.0;
            }
        }
        let bins = warped.first().map_or(0, Vec::len);
        let synthesized = vocoder.synthesize(warped.into_iter().flatten().collect(), bins, f0.iter().map(|&f| f as f32).collect())?;
        let mut result = vec![0.0f32; frames * hop];
        let copied = synthesized.len().min(result.len());
        result[..copied].copy_from_slice(&synthesized[..copied]);
        let peak = result.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        if peak > 0.99 {
            let scale = 0.99 / peak;
            result.iter_mut().for_each(|s| *s *= scale);
        }
        Ok(result)
    }
}

impl Renderer for CoeiroinkRenderer {
    fn name(&self) -> &str {
        COEIROINK
    }

    fn singer_type(&self) -> USingerType {
        USingerType::Coeiroink
    }

    fn supports_expression(&self, descriptor: &UExpressionDescriptor) -> bool {
        SUPPORTED_EXPRESSIONS.contains(&descriptor.abbr.as_str())
    }

    fn phrase_padding(&self, _singer: Option<&SingerRef>, _phonemes: &[&UPhoneme]) -> (f64, f64) {
        (HEAD_MS, TAIL_MS)
    }

    fn layout(&self, phrase: &RenderPhrase) -> anyhow::Result<RenderResult> {
        Ok(RenderResult { samples: None, leading_ms: HEAD_MS, position_ms: phrase.position_ms, estimated_length_ms: HEAD_MS + phrase.duration_ms + TAIL_MS })
    }

    fn render(&self, phrase: &RenderPhrase, context: &RenderContext) -> anyhow::Result<RenderResult> {
        let _guard = RENDER_LOCK.lock();
        if context.cancellation.is_cancelled() {
            return Ok(RenderResult::default());
        }
        let phones: Vec<&str> = phrase.phones.iter().map(|p| p.phoneme.as_str()).collect();
        let progress_info = format!("Track {}: {COEIROINK} \"{}\"", context.track_no + 1, phones.join(" "));
        context.progress.complete(0, &progress_info);
        let wav_path = PathManager::inst().cache_path.join(format!("coe-{:016x}-{CACHE_VERSION}.wav", phrase.hash));
        phrase.add_cache_file(&wav_path);
        let mut result = self.layout(phrase)?;
        if !wav_path.is_file() {
            let samples = self.synthesize(phrase, context)?;
            let Some(samples) = samples.filter(|_| !context.cancellation.is_cancelled()) else {
                return Ok(RenderResult::default());
            };
            write_mono16_wav(&wav_path, &samples)?;
        }
        context.progress.complete(phrase.phones.len() as i32, &progress_info);
        result.samples = Some(get_mono_samples(&open_file(&wav_path)?)?);
        apply_dynamics(phrase, &mut result);
        Ok(result)
    }

    fn suggested_expressions(&self, _singer: Option<&SingerRef>, _settings: &URenderSettings) -> Vec<UExpressionDescriptor> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(phoneme: &str, position_ms: f64, end_ms: f64, note_index: usize) -> SyllablePhone<'_> {
        SyllablePhone { phoneme, position_ms, end_ms, tone: 60, note_index: Some(note_index) }
    }

    fn describe(syllables: &[CoeiroinkSyllable]) -> Vec<(String, f64, f64, Option<f64>, bool)> {
        syllables.iter().map(|s| (s.mora.to_string(), s.start_ms, s.end_ms, s.consonant_ms, s.pause_before)).collect()
    }

    #[test]
    fn consonant_phones_join_their_vowels() {
        let phones = vec![phone("ka", 950.0, 1000.0, 0), phone("a", 1000.0, 1500.0, 0), phone("R", 1500.0, 1600.0, 1), phone("s", 1580.0, 1600.0, 2), phone("あい", 1600.0, 2000.0, 2)];

        let syllables = build_syllables(&phones);

        assert_eq!(
            describe(&syllables),
            vec![
                ("k a".into(), 1000.0, 1500.0, Some(50.0), false),
                ("s a".into(), 1600.0, 1800.0, Some(20.0), true),
                ("i".into(), 1800.0, 2000.0, None, false),
            ]
        );
    }

    #[test]
    fn unknown_phonemes_are_skipped() {
        let phones = vec![phone("xyz", 0.0, 100.0, 0), phone("か", 100.0, 200.0, 1), phone("a", 200.0, 300.0, 2)];

        assert_eq!(describe(&build_syllables(&phones)), vec![("k a".into(), 100.0, 200.0, None, false), ("a".into(), 200.0, 300.0, None, false)]);
    }

    #[test]
    fn seed_hashes_the_ids_as_little_endian_longs() {
        let ids = [1i64, 2, 3];
        let bytes: Vec<u8> = ids.iter().flat_map(|i| i.to_le_bytes()).collect();

        assert_eq!(seed(&ids), (xxh64(&bytes, 0) & 0x7fff_ffff) as i32);
        assert!(seed(&ids) >= 0);
    }

    #[test]
    fn voiced_frames_are_vowels_and_voiced_consonants() {
        let syllables = vec![CoeiroinkSyllable {
            mora: CoeiroinkMora::new(Some("m"), "a"),
            start_ms: 0.0,
            end_ms: 100.0,
            tone: 60,
            consonant_ms: None,
            pause_before: false,
        }];
        let plan = timeline::build_plan(&syllables, false);

        assert_eq!(plan.tokens, vec!["^", "m", "a", "$"]);
        assert_eq!(voiced_mask(&plan, &[1, 2, 2, 1]), vec![false, true, true, true, true, false]);
    }

    #[test]
    fn padding_is_fixed() {
        assert_eq!(CoeiroinkRenderer.phrase_padding(None, &[]), (HEAD_MS, TAIL_MS));
        assert!(CoeiroinkRenderer.suggested_expressions(None, &URenderSettings::default()).is_empty());
    }
}
