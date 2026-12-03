//! `NeutrinoRenderer`: phrases rendered by NEUTRINO from HTS labels, with WORLD or NSF.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use openutau_audio::format::{correct_sample_scale, get_mono_samples, get_samples, open_file, write_mono16_wav};
use openutau_audio::sample_provider::VecSampleProvider;
use openutau_core::ustx::{abbr, Singer, SingerRef, UExpressionDescriptor, URenderSettings, USingerType};
use openutau_core::util::path_manager::PathManager;
use openutau_core::util::{music_math, preferences};
use openutau_hts::dictionary::HtsDictionary;
use openutau_hts::phonemizer::null_reference;
use openutau_hts::renderer::{HtsLabelWriter, HtsPadding, HtsRenderHooks, HtsRenderNote, HtsRenderPhrase, MonoLabel};
use openutau_hts::util::{round, HashWriter};
use openutau_hts::HtsPhoneme;
use openutau_phonemizers::g2p::G2pRef;
use openutau_render::renderers::apply_dynamics;
use openutau_render::{RenderContext, RenderPhrase, RenderPitchResult, RenderResult, Renderer};
use openutau_voicevox::f0_smoother::F0Smoother;
use openutau_worldline::{world_synthesize, Aperiodicity, Controls, Spectrum};
use parking_lot::Mutex;

use crate::phonemizer::{default_flags, load_dictionary};
use crate::process::{self, run, run_neutrino};
use crate::singer::NeutrinoSinger;
use crate::utils::{self, NeutrinoPaths, NeutrinoVersion, TABLE_FILE};

/// C# `Renderers.NEUTRINO`.
pub const NEUTRINO: &str = "NEUTRINO";
pub const NTYP: &str = "ntyp";
pub const NMOD: &str = "nmod";
pub const NMEL: &str = "nmel";
pub const SMOC: &str = "smoc";

const RENDER_TYPES: [&str; 2] = ["WORLD", "NSF"];
const RENDER_MODES: [&str; 3] = ["Elements", "Standard", "Advanced"];
const SUPPORTED_EXPRESSIONS: [&str; 11] =
    [abbr::DYN, abbr::PITD, abbr::SHFT, abbr::GENC, abbr::TENC, abbr::BREC, abbr::VOIC, abbr::DIR, NTYP, NMOD, SMOC];
const FRAME_PERIOD: f64 = 5.0;
/// The frame period of NEUTRINO 3, 99.84 frames per second.
const V3_FRAME_MS: f64 = 9.984;

static RENDER_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct State {
    dictionary: HtsDictionary,
    g2p: Option<G2pRef>,
    paths: NeutrinoPaths,
    has_client: bool,
    sample_rate: i32,
    set_up_version: NeutrinoVersion,
    /// The version of the singer last rendered, which `LoadRenderedPitch` reads.
    singer_version: Option<String>,
}

pub struct NeutrinoRenderer {
    state: Mutex<State>,
}

impl Default for NeutrinoRenderer {
    fn default() -> Self {
        NeutrinoRenderer { state: Mutex::new(State { sample_rate: 48000, ..Default::default() }) }
    }
}

fn neutrino_singer(phrase: &RenderPhrase) -> Option<&NeutrinoSinger> {
    phrase.singer.as_ref()?.as_any().downcast_ref::<NeutrinoSinger>()
}

fn tone_shift(phrase: &RenderPhrase) -> i32 {
    phrase.phones.first().map_or(0, |p| p.tone_shift)
}

/// `HashWithToneShift`: StyleShift is not in the phrase hashes, so it is mixed into the cache keys.
pub fn hash_with_tone_shift(base_hash: u64, tone_shift: i32) -> u64 {
    let mut writer = HashWriter::default();
    writer.u64(base_hash);
    writer.i32(tone_shift);
    writer.digest()
}

/// `LoadFile`: little-endian floats.
pub fn load_floats(path: &Path) -> Vec<f64> {
    match std::fs::read(path) {
        Ok(bytes) => bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64).collect(),
        Err(_) => Vec::new(),
    }
}

/// `SaveFile`.
pub fn save_floats(path: &Path, values: &[f64]) {
    let bytes: Vec<u8> = values.iter().flat_map(|v| (*v as f32).to_le_bytes()).collect();
    if let Err(e) = std::fs::write(path, bytes) {
        log::error!("Error: {e}");
    }
}

/// `SampleCurve`: the 5-tick curve at each frame between the padding, `default_value` in it.
#[allow(clippy::too_many_arguments)]
pub fn sample_curve(
    phrase: &RenderPhrase,
    curve: Option<&[f32]>,
    default_value: f64,
    frame_ms: f64,
    length: usize,
    head_frames: usize,
    tail_frames: usize,
    convert: impl Fn(f64) -> f64,
) -> Vec<f64> {
    const INTERVAL: f64 = 5.0;
    let mut result = vec![0.0; length];
    let Some(curve) = curve else {
        result.fill(default_value);
        return result;
    };
    for i in 0..length.saturating_sub(head_frames + tail_frames) {
        let pos_ms = phrase.position_ms - phrase.leading_ms + i as f64 * frame_ms;
        let ticks = phrase.time_axis.ms_pos_to_tick_pos(pos_ms) - (phrase.position - phrase.leading);
        let index = ((ticks as f64 / INTERVAL) as i32).max(0) as usize;
        if index < curve.len() {
            result[i + head_frames] = convert(curve[index] as f64);
        }
    }
    result[..head_frames.min(length)].fill(default_value);
    result[length.saturating_sub(tail_frames)..].fill(default_value);
    result
}

struct Hooks {
    version: NeutrinoVersion,
}

impl HtsRenderHooks for Hooks {
    fn phoneme_context(&self, phonemes: &mut [HtsPhoneme], _render_note: &HtsRenderNote) {
        default_flags(phonemes);
    }

    /// NEUTRINO 2.7 reads the mono timing in 10 ms steps.
    fn mono_labels(&self, labels: &mut [MonoLabel]) {
        if self.version == NeutrinoVersion::V27 {
            for label in labels {
                label.start_ms = round(label.start_ms / 10.0) * 10.0;
                label.end_ms = round(label.end_ms / 10.0) * 10.0;
            }
        }
    }
}

/// The cache files of one phrase.
pub struct NeutrinoFiles {
    pub tmp_path: PathBuf,
    pub wav: PathBuf,
    pub f0: PathBuf,
    pub editor_f0: PathBuf,
    pub melspec: PathBuf,
    pub mgc: PathBuf,
    pub bap: PathBuf,
    pub full_score: PathBuf,
    pub mono_timing: PathBuf,
}

impl NeutrinoFiles {
    pub fn new(cache_path: &Path, pre_effect_hash: u64, hash: u64, tone_shift: i32) -> Self {
        let tmp_path = cache_path.join(format!("ne-{pre_effect_hash:016x}_temp"));
        let score = hash_with_tone_shift(pre_effect_hash, tone_shift);
        let frames = hash_with_tone_shift(hash, tone_shift);
        let file = |name: String| tmp_path.join(name);
        NeutrinoFiles {
            wav: file(format!("ne-{frames}.wav")),
            f0: file(format!("ne-{frames}.f0")),
            editor_f0: file(format!("ne-{frames}-edit.f0")),
            melspec: file(format!("ne-{frames}.melspec")),
            mgc: file(format!("ne-{frames}.mgc")),
            bap: file(format!("ne-{frames}.bap")),
            full_score: file(format!("ne-{score}_full_score.lab")),
            mono_timing: file(format!("ne-{score}_mono_timing.lab")),
            tmp_path,
        }
    }
}

fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

/// `NsfModel` of the `nmod` flag value, with its sample rate.
pub fn nsf_model(mode: Option<i32>, sample_rate: i32) -> (&'static str, i32) {
    match mode {
        Some(4) => ("va", 48000),
        Some(3) => ("vs", 48000),
        Some(2) => ("ve", 24000),
        _ => ("vs", sample_rate),
    }
}

impl NeutrinoRenderer {
    fn set_up(&self, state: &mut State, singer: &NeutrinoSinger) {
        let version = singer.singer_version();
        let base_path = match utils::resolve_base_path(&version) {
            Ok(path) => path,
            Err(error) => {
                log::error!("{error}");
                return;
            }
        };
        let loaded = load_dictionary(&base_path, singer.text_file_encoding().encoding()).and_then(|mut dictionary| {
            let g2p = dictionary.build_g2p()?;
            Ok((dictionary, g2p))
        });
        match loaded {
            Ok((dictionary, g2p)) => {
                state.dictionary = dictionary;
                state.g2p = Some(g2p);
            }
            Err(e) => {
                log::error!("failed to load dictionary from {TABLE_FILE}: {e:#}");
                return;
            }
        }
        state.paths = NeutrinoPaths::create(&base_path);
        state.has_client = state.paths.has_client();
        process::ensure_server_started(&state.paths.neutrino_server, Some(process::NEUTRINO_SERVER_PORT));
        process::ensure_server_started(&state.paths.vocoder_server, Some(process::VOCODER_SERVER_PORT));
        state.set_up_version = utils::detect_version(&version);
    }

    fn write_labels(&self, state: &State, phrase: &RenderPhrase, files: &NeutrinoFiles, version: NeutrinoVersion) -> anyhow::Result<()> {
        let g2p = state.g2p.as_ref().ok_or_else(null_reference)?;
        let writer = HtsLabelWriter { dictionary: &state.dictionary, g2p: g2p.as_ref(), lang: "JPN" };
        let padding = HtsPadding::of(&phrase.time_axis, phrase.position, phrase.duration);
        let labels = writer.process_part(&Hooks { version }, &HtsRenderPhrase::from_phrase(phrase), padding);
        labels.write(&files.full_score, &files.mono_timing)
    }

    fn neutrino(&self, state: &State, args: &str) -> anyhow::Result<()> {
        let client: &Path = if state.has_client { &state.paths.neutrino_client } else { Path::new("") };
        run_neutrino(client, &state.paths.neutrino, args)?;
        Ok(())
    }

    fn no_wav(&self, mut result: RenderResult, files: &NeutrinoFiles, args: &str) -> RenderResult {
        log::error!("NEUTRINO produced no wav at {}. args: {args}", files.wav.display());
        result.samples = Some(Vec::new());
        result
    }

    /// The NEUTRINO 2.7 render; `Ok(Err(result))` ends the render with that result.
    fn render_v27(&self, state: &mut State, phrase: &RenderPhrase, context: &RenderContext, files: &NeutrinoFiles, padding: HtsPadding, model_dir: &str) -> anyhow::Result<Option<RenderResult>> {
        let threads = preferences::get().num_render_threads;
        let tone_shift = tone_shift(phrase);
        let phone = &phrase.phones[0];
        let flag = |abbr: &str| phone.flags.iter().find(|f| f.2 == abbr);
        let engine = flag(NTYP).map(|f| f.0.as_str()).unwrap_or_default();
        let (full, mono, f0, mel) = (quoted(&files.full_score), quoted(&files.mono_timing), quoted(&files.f0), quoted(&files.melspec));
        let head_frames = round(padding.head_ms / FRAME_PERIOD) as usize;
        let tail_frames = round(padding.tail_ms / FRAME_PERIOD) as usize;
        let editor_f0 = |frames: usize| sample_curve(phrase, Some(&phrase.pitches), 0.0, FRAME_PERIOD, frames, head_frames, tail_frames, |x| music_math::tone_to_freq(x * 0.01));
        if engine == "NSF" {
            let (nsf, sample_rate) = nsf_model(flag(NMOD).and_then(|f| f.1), state.sample_rate);
            state.sample_rate = sample_rate;
            if !files.f0.is_file() || !files.melspec.is_file() {
                self.neutrino(state, &format!("{full} {mono} {f0} {mel} \"{model_dir}\" -s -n 1 -o {threads} -k {tone_shift} -m -t"))?;
            }
            if context.cancellation.is_cancelled() {
                return Ok(Some(RenderResult::default()));
            }
            if !files.wav.is_file() && files.f0.is_file() && files.melspec.is_file() {
                let f0_arg = if phone.direct {
                    f0.clone()
                } else {
                    let frames = load_floats(&files.f0).len();
                    save_floats(&files.editor_f0, &editor_f0(frames));
                    quoted(&files.editor_f0)
                };
                let args = format!(
                    "{f0_arg} {mel} \"{model_dir}{nsf}.bin\" {} -l {mono} -n 1 -p {threads} -s{} -m -t",
                    quoted(&files.wav),
                    state.sample_rate / 1000
                );
                if state.paths.vocoder_client.is_file() {
                    run(&state.paths.vocoder_client, &args)?;
                } else {
                    run(&state.paths.nsf, &args)?;
                }
                if !files.wav.is_file() {
                    return Ok(Some(self.no_wav(RenderResult::default(), files, &args)));
                }
            }
            return Ok(None);
        }
        let (mgc, bap) = (quoted(&files.mgc), quoted(&files.bap));
        if !files.f0.is_file() || !files.mgc.is_file() || !files.bap.is_file() {
            self.neutrino(state, &format!("{full} {mono} {f0} {mel} \"{model_dir}\" -w {mgc} {bap} -s -n 1 -o {threads} -k {tone_shift} -m -t"))?;
        }
        if context.cancellation.is_cancelled() {
            return Ok(Some(RenderResult::default()));
        }
        if files.wav.is_file() || !files.f0.is_file() || !files.mgc.is_file() || !files.bap.is_file() {
            return Ok(None);
        }
        if phone.direct {
            let gen = flag(abbr::GEN).ok_or_else(null_reference)?;
            let gender = gen.1.map_or(1.0, |v| 1.0 + v as f32 / 100.0);
            let breathiness = flag(abbr::BRE).ok_or_else(null_reference)?.1.map_or(0.0, |v| v as f32);
            let args = format!("{f0} {mgc} {bap} {} -n 1 -m {gender} -b {breathiness} -t", quoted(&files.wav));
            // vocoder_server only speaks NSF, so WORLD always runs directly.
            run(&state.paths.world, &args)?;
            if !files.wav.is_file() {
                return Ok(Some(self.no_wav(RenderResult::default(), files, &args)));
            }
            return Ok(None);
        }
        let f0 = load_floats(&files.f0);
        let mgc = load_floats(&files.mgc);
        let bap = load_floats(&files.bap);
        let frames = f0.len();
        let mut editor_f0 = editor_f0(frames);
        let curve = |curve: &Option<Arc<Vec<f32>>>, default_value: f64, convert: fn(f64) -> f64| {
            sample_curve(phrase, curve.as_deref().map(Vec::as_slice), default_value, FRAME_PERIOD, frames, head_frames, tail_frames, convert)
        };
        let gender = curve(&phrase.gender, 0.5, |x| 0.5 + 0.005 * x);
        let tension = curve(&phrase.tension, 0.5, |x| 0.5 + 0.005 * x);
        let breathiness = curve(&phrase.breathiness, 0.5, |x| 0.5 + 0.005 * x);
        let voicing = curve(&phrase.voicing, 1.0, |x| 0.01 * x);
        for (editor, &model) in editor_f0.iter_mut().zip(&f0) {
            if model < 50.0 {
                *editor = 0.0;
            }
        }
        let controls = Controls { gender: Some(&gender), tension: Some(&tension), breathiness: Some(&breathiness), voicing: Some(&voicing) };
        let samples = world_synthesize(&editor_f0, Spectrum::Mgc { data: &mgc, size: 60 }, Aperiodicity::Bap(&bap), 2048, FRAME_PERIOD, state.sample_rate, &controls);
        let mut floats: Vec<f32> = samples.into_iter().map(|s| s as f32).collect();
        correct_sample_scale(&mut floats);
        // C# resamples with NWaves; the WDL resampler of the audio crate is used instead.
        let floats = get_samples(Box::new(VecSampleProvider::new(Arc::new(floats), state.sample_rate as u32, 1)));
        write_mono16_wav(&files.wav, &floats)?;
        Ok(None)
    }

    fn render_v3(&self, state: &State, phrase: &RenderPhrase, context: &RenderContext, files: &NeutrinoFiles, padding: HtsPadding, model_dir: &str) -> anyhow::Result<Option<RenderResult>> {
        let tone_shift = tone_shift(phrase);
        let direct = phrase.phones[0].direct;
        let (full, mono, f0, mel, wav) = (quoted(&files.full_score), quoted(&files.mono_timing), quoted(&files.f0), quoted(&files.melspec), quoted(&files.wav));
        let editor = quoted(&files.editor_f0);
        let args = |f0: &str, skip: &str| format!("{full} {mono} {f0} {mel} {wav} \"{model_dir}\" {skip} -k {tone_shift} -m -t");
        if !files.f0.is_file() {
            self.neutrino(state, &args(&f0, "--skip-timing --skip-melspec --skip-wav"))?;
        }
        if context.cancellation.is_cancelled() {
            return Ok(Some(RenderResult::default()));
        }
        if files.f0.is_file() && !files.melspec.is_file() {
            if !direct {
                let frames = load_floats(&files.f0).len();
                let head_frames = (padding.head_ms / 1000.0 * 99.84).ceil() as usize;
                let tail_frames = (padding.tail_ms / 1000.0 * 99.84).floor() as usize;
                let editor_f0 = sample_curve(phrase, Some(&phrase.pitches), 0.0, V3_FRAME_MS, frames, head_frames, tail_frames, |x| music_math::tone_to_freq(x * 0.01));
                save_floats(&files.editor_f0, &editor_f0);
            }
            self.neutrino(state, &args(if direct { &f0 } else { &editor }, "--skip-timing --skip-f0 --skip-wav"))?;
        }
        if context.cancellation.is_cancelled() {
            return Ok(Some(RenderResult::default()));
        }
        if !files.wav.is_file() && files.f0.is_file() && files.melspec.is_file() {
            let args = args(if direct { &f0 } else { &editor }, "--skip-timing --skip-f0 --skip-melspec");
            self.neutrino(state, &args)?;
            if !files.wav.is_file() {
                return Ok(Some(self.no_wav(RenderResult::default(), files, &args)));
            }
        }
        Ok(None)
    }

    fn rendered_pitch(&self, phrase: &RenderPhrase, version: NeutrinoVersion) -> anyhow::Result<Option<RenderPitchResult>> {
        let files = NeutrinoFiles::new(&PathManager::inst().cache_path, phrase.pre_effect_hash, phrase.hash, tone_shift(phrase));
        if !files.f0.is_file() {
            return Ok(None);
        }
        let mut f0 = load_floats(&files.f0);
        let padding = HtsPadding::of(&phrase.time_axis, phrase.position, phrase.duration);
        let (head_frames, tail_frames) = if version == NeutrinoVersion::V3 {
            (round(padding.head_ms / 1000.0 * 99.84) as usize, round(padding.tail_ms / 1000.0 * 99.84) as usize)
        } else {
            (round(padding.head_ms / FRAME_PERIOD) as usize, round(padding.tail_ms / FRAME_PERIOD) as usize)
        };
        if let Some((_, curve)) = phrase.curves.iter().find(|(abbr, _)| abbr == SMOC) {
            let widths = sample_curve(phrase, Some(curve), 0.0, FRAME_PERIOD, f0.len(), head_frames, tail_frames, |x| x);
            let mut smoother = F0Smoother::new(&f0);
            smoother.smoothen_width_list = widths.iter().map(|&w| w as i32).collect();
            f0 = smoother.get_smoothened_f0_list(&f0)?;
        }
        let ratio = 2f64.powf(-tone_shift(phrase) as f64 / 12.0);
        let tones: Vec<f32> = f0.iter().map(|&f| music_math::freq_to_tone(f * ratio) as f32).collect();
        let layout = self.layout(phrase)?;
        let step = if version == NeutrinoVersion::V3 { 10.0 } else { FRAME_PERIOD };
        let mut t = layout.position_ms - layout.leading_ms;
        let ticks = tones
            .iter()
            .map(|_| {
                t += step;
                (phrase.time_axis.ms_pos_to_tick_pos(t) - phrase.position) as f32
            })
            .collect();
        Ok(Some(RenderPitchResult { ticks, tones, retake_mask: None, voiced: None }))
    }
}

impl Renderer for NeutrinoRenderer {
    fn name(&self) -> &str {
        NEUTRINO
    }

    fn singer_type(&self) -> USingerType {
        USingerType::Neutrino
    }

    fn supports_render_pitch(&self) -> bool {
        true
    }

    fn supports_expression(&self, descriptor: &UExpressionDescriptor) -> bool {
        SUPPORTED_EXPRESSIONS.contains(&descriptor.abbr.as_str())
    }

    /// One bar of silence at each end.
    fn layout(&self, phrase: &RenderPhrase) -> anyhow::Result<RenderResult> {
        let padding = HtsPadding::of(&phrase.time_axis, phrase.position, phrase.duration);
        Ok(RenderResult {
            samples: None,
            leading_ms: padding.head_ms,
            position_ms: phrase.position_ms,
            estimated_length_ms: padding.head_ms + phrase.duration_ms + padding.tail_ms,
        })
    }

    fn render(&self, phrase: &RenderPhrase, context: &RenderContext) -> anyhow::Result<RenderResult> {
        let _guard = RENDER_LOCK.lock();
        if context.cancellation.is_cancelled() {
            return Ok(RenderResult::default());
        }
        let phones: Vec<&str> = phrase.phones.iter().map(|p| p.phoneme.as_str()).collect();
        let progress_info = format!("Track {}: {NEUTRINO} \"{}\"", context.track_no + 1, phones.join(" "));
        context.progress.complete(0, &progress_info);
        let singer = neutrino_singer(phrase).ok_or_else(null_reference)?;
        let singer_version = singer.singer_version();
        let version = utils::detect_version(&singer_version);
        let mut state = self.state.lock();
        state.singer_version = Some(singer_version.clone());
        if state.g2p.is_none() || state.paths.neutrino.as_os_str().is_empty() || state.set_up_version != version {
            self.set_up(&mut state, singer);
        }
        let mut result = self.layout(phrase)?;
        let padding = HtsPadding::of(&phrase.time_axis, phrase.position, phrase.duration);
        let files = NeutrinoFiles::new(&PathManager::inst().cache_path, phrase.pre_effect_hash, phrase.hash, tone_shift(phrase));
        std::fs::create_dir_all(&files.tmp_path)?;
        let model_dir = utils::model_dir(&singer.location());
        if !files.full_score.is_file() && !files.mono_timing.is_file() {
            self.write_labels(&state, phrase, &files, version)?;
        }
        let ended = match version {
            NeutrinoVersion::V27 => self.render_v27(&mut state, phrase, context, &files, padding, &model_dir)?,
            NeutrinoVersion::V3 => self.render_v3(&state, phrase, context, &files, padding, &model_dir)?,
            NeutrinoVersion::Unsupported => {
                log::error!("Unsupported NEUTRINO version: {singer_version}");
                result.samples = Some(Vec::new());
                return Ok(result);
            }
        };
        if let Some(ended) = ended {
            return Ok(if ended.samples.is_some() { RenderResult { samples: ended.samples, ..result } } else { ended });
        }
        context.progress.complete(phrase.phones.len() as i32, &progress_info);
        if files.wav.is_file() {
            match open_file(&files.wav).and_then(|file| get_mono_samples(&file)) {
                Ok(samples) => {
                    result.samples = Some(samples);
                    apply_dynamics(phrase, &mut result);
                }
                Err(e) => {
                    log::error!("{e}");
                    result.samples = Some(Vec::new());
                }
            }
        }
        Ok(result)
    }

    fn load_rendered_pitch(&self, phrase: &RenderPhrase) -> Option<RenderPitchResult> {
        let version = utils::detect_version(self.state.lock().singer_version.as_deref()?);
        match self.rendered_pitch(phrase, version) {
            Ok(result) => result,
            Err(e) => {
                log::error!("Failed to load rendered pitch. {e:#}");
                None
            }
        }
    }

    fn suggested_expressions(&self, _singer: Option<&SingerRef>, _settings: &URenderSettings) -> Vec<UExpressionDescriptor> {
        vec![
            UExpressionDescriptor::options("NEUTRINO engine type (~2.x)", NTYP, false, &RENDER_TYPES),
            UExpressionDescriptor::options("NEUTRINO engine mode (~2.x)", NMOD, false, &RENDER_MODES),
            UExpressionDescriptor::curve("pitch smoothened (curve)", SMOC, 0.0, 10.0, 0.0),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_shift_changes_every_cache_key() {
        let a = NeutrinoFiles::new(Path::new("c"), 1, 2, 0);
        let b = NeutrinoFiles::new(Path::new("c"), 1, 2, 3);

        assert_eq!(a.tmp_path, Path::new("c").join("ne-0000000000000001_temp"));
        assert_ne!(a.wav, b.wav);
        assert_ne!(a.full_score, b.full_score);
        let frames = hash_with_tone_shift(2, 0);
        assert_eq!(a.wav, a.tmp_path.join(format!("ne-{frames}.wav")));
        assert_eq!(a.editor_f0, a.tmp_path.join(format!("ne-{frames}-edit.f0")));
        assert_eq!(a.mono_timing, a.tmp_path.join(format!("ne-{}_mono_timing.lab", hash_with_tone_shift(1, 0))));
    }

    #[test]
    fn floats_round_trip_as_single_precision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.f0");

        save_floats(&path, &[1.5, -2.25, 440.0]);

        assert_eq!(load_floats(&path), vec![1.5, -2.25, 440.0]);
        assert!(load_floats(&dir.path().join("missing.f0")).is_empty());
    }

    #[test]
    fn nsf_modes_pick_the_model_and_rate() {
        assert_eq!(nsf_model(Some(4), 24000), ("va", 48000));
        assert_eq!(nsf_model(Some(3), 24000), ("vs", 48000));
        assert_eq!(nsf_model(Some(2), 48000), ("ve", 24000));
        assert_eq!(nsf_model(None, 24000), ("vs", 24000));
    }

    #[test]
    fn version_27_labels_snap_to_10_ms() {
        let mut labels = vec![MonoLabel { symbol: "a".into(), start_ms: 2004.0, end_ms: 2015.0 }];

        Hooks { version: NeutrinoVersion::V3 }.mono_labels(&mut labels);
        assert_eq!(labels[0].end_ms, 2015.0);
        Hooks { version: NeutrinoVersion::V27 }.mono_labels(&mut labels);
        assert_eq!((labels[0].start_ms, labels[0].end_ms), (2000.0, 2020.0));
    }

    #[test]
    fn expressions_are_the_engine_options_and_smoothing() {
        let renderer = NeutrinoRenderer::default();
        let expressions = renderer.suggested_expressions(None, &URenderSettings::default());

        let abbrs: Vec<&str> = expressions.iter().map(|e| e.abbr.as_str()).collect();
        assert_eq!(abbrs, vec![NTYP, NMOD, SMOC]);
        assert_eq!(expressions[0].options.as_deref(), Some(&["WORLD".to_string(), "NSF".into()][..]));
        assert_eq!(expressions[1].options.as_deref(), Some(&["Elements".to_string(), "Standard".into(), "Advanced".into()][..]));
        assert!(renderer.supports_expression(&expressions[2]));
        assert!(!renderer.supports_expression(&UExpressionDescriptor::curve("", abbr::CLR, 0.0, 1.0, 0.0)));
    }
}
