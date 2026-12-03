//! `NeutrinoLabelPhonemizer`: phoneme timing estimated by NEUTRINO from the HTS score.

use std::path::{Path, PathBuf};

use openutau_core::api::{Note, Phoneme, Phonemizer, PhonemizerContext, PhonemizerResult};
use openutau_core::ustx::SingerRef;
use openutau_core::util::preferences;
use openutau_hts::dictionary::HtsDictionary;
use openutau_hts::phonemizer::{null_reference, HtsLabelPhonemizer, HtsPaths, HtsPhonemizerBase, HtsPhonemizerHooks, ScoreNote};
use openutau_hts::{HtsNote, HtsPhoneme};

use crate::process;
use crate::singer::NeutrinoSinger;
use crate::utils::{self, NeutrinoPaths, NeutrinoVersion, CONF_FILE, TABLE_FILE};

fn neutrino_singer(singer: &Option<SingerRef>) -> Option<&NeutrinoSinger> {
    singer.as_ref()?.as_any().downcast_ref::<NeutrinoSinger>()
}

/// The dictionary of an installation with the lyrics OpenUtau writes for rests and breaths.
pub fn load_dictionary(base_path: &Path, encoding: &'static encoding_rs::Encoding) -> anyhow::Result<HtsDictionary> {
    let mut dictionary = HtsDictionary::default();
    dictionary.load_dict(&utils::dic_path(base_path, CONF_FILE), encoding)?;
    dictionary.load_dict(&utils::dic_path(base_path, TABLE_FILE), encoding)?;
    add_openutau_lyrics(&mut dictionary)?;
    Ok(dictionary)
}

pub fn add_openutau_lyrics(dictionary: &mut HtsDictionary) -> anyhow::Result<()> {
    dictionary.add("R", &["pau"])?;
    dictionary.add("-", &["pau"])?;
    dictionary.add("SP", &["pau"])?;
    dictionary.add("AP", &["br"])
}

/// `PhraseAdjustments`: a macron lyric sings the vowel of the lyric before it.
pub fn adjust_macrons(phrase: &mut [Vec<ScoreNote>], base: &HtsPhonemizerBase) -> anyhow::Result<()> {
    let g2p = base.g2p()?;
    let macrons = base.dictionary.phone_dict.get("MACRON").ok_or_else(|| anyhow::anyhow!("The given key 'MACRON' was not present in the dictionary."))?;
    for i in 1..phrase.len() {
        let lyric = phrase[i][0].lyric()?.to_string();
        if !macrons.contains(&lyric) || !g2p.is_valid_symbol(&lyric) {
            continue;
        }
        let prev = phrase[i - 1][0].lyric()?;
        let symbols = g2p.query(prev).ok_or_else(|| anyhow::anyhow!("Value cannot be null. (Parameter 'source')"))?;
        if let Some(vowel) = symbols.into_iter().find(|s| base.dictionary.vowels.contains(s)).filter(|v| !v.is_empty()) {
            phrase[i][0].lyric = Some(vowel);
        }
    }
    Ok(())
}

/// NEUTRINO marks macron notes in the language dependent context of sung notes.
pub fn macron_note_context(note: &mut HtsNote, lyric: &str, dictionary: &HtsDictionary) {
    if !note.is_rest && !note.is_slur {
        note.lang_dependent = if dictionary.macron_lyrics.iter().any(|m| m == lyric) { "1" } else { "0" }.into();
    }
}

/// The NEUTRINO default of the first flag.
pub fn default_flags(phonemes: &mut [HtsPhoneme]) {
    phonemes.iter_mut().for_each(|p| p.flag1 = "00".into());
}

/// The timing-only arguments of `SendScore`, `None` for unsupported versions.
#[allow(clippy::too_many_arguments)]
pub fn timing_args(version: NeutrinoVersion, paths: &HtsPaths, f0: &Path, melspec: &Path, wav: &Path, model_dir: &str, tone_shift: i32, threads: i32) -> Option<String> {
    let full = paths.full_score_path.display();
    let mono = paths.mono_timing_path.display();
    let (f0, melspec, wav) = (f0.display(), melspec.display(), wav.display());
    match version {
        NeutrinoVersion::V27 => Some(format!("{full} {mono} {f0} {melspec} {model_dir} -a -k {tone_shift} -d 3 -n 1 -p {threads} -m -t")),
        NeutrinoVersion::V3 => Some(format!(
            "\"{full}\" \"{mono}\" \"{f0}\" \"{melspec}\" \"{wav}\" \"{model_dir}\" --skip-f0 --skip-melspec --skip-wav -k {tone_shift} -m -t"
        )),
        NeutrinoVersion::Unsupported => None,
    }
}

struct Hooks<'a> {
    singer: Option<&'a NeutrinoSinger>,
    neutrino: &'a Path,
    neutrino_client: &'a Path,
}

impl HtsPhonemizerHooks for Hooks<'_> {
    fn phrase_adjustments(&self, phrase: &mut [Vec<ScoreNote>], base: &HtsPhonemizerBase) -> anyhow::Result<()> {
        adjust_macrons(phrase, base)
    }

    fn note_context(&self, note: &mut HtsNote, score_note: &ScoreNote, base: &HtsPhonemizerBase) -> anyhow::Result<()> {
        macron_note_context(note, score_note.lyric()?, &base.dictionary);
        Ok(())
    }

    fn phoneme_context(&self, phonemes: &mut [HtsPhoneme], _notes: &[ScoreNote], _base: &HtsPhonemizerBase) -> anyhow::Result<()> {
        default_flags(phonemes);
        Ok(())
    }

    fn send_score(&self, phrase: &[Vec<ScoreNote>], paths: &HtsPaths, ctx: &PhonemizerContext) -> anyhow::Result<()> {
        let singer = self.singer.ok_or_else(null_reference)?;
        let singer_version = singer.singer_version();
        if singer_version.is_empty() || !paths.full_score_path.is_file() || paths.mono_timing_path.is_file() {
            return Ok(());
        }
        let name_hash = format!("{:016x}", singer.voicebank_name_hash());
        let f0 = paths.hts_tmp_path.join(format!("{name_hash}_tmp.f0"));
        let melspec = paths.hts_tmp_path.join(format!("{name_hash}_tmp.melspec"));
        let wav = paths.hts_tmp_path.join(format!("{name_hash}_tmp.wav"));
        let model_dir = utils::model_dir(&openutau_core::ustx::Singer::location(singer));
        let tone_shift = phrase[0][0].phoneme_attributes.iter().find(|a| a.index == 0).and_then(|a| a.tone_shift).unwrap_or_else(|| ctx.parent_tone_shift());
        let threads = preferences::get().num_render_threads;
        let Some(args) = timing_args(utils::detect_version(&singer_version), paths, &f0, &melspec, &wav, &model_dir, tone_shift, threads) else {
            log::error!("Unsupported NEUTRINO version: {singer_version}");
            return Ok(());
        };
        log::info!("NEUTRINO timing args: {args}");
        process::run_neutrino(self.neutrino_client, self.neutrino, &args)?;
        Ok(())
    }
}

#[derive(Default)]
pub struct NeutrinoLabelPhonemizer {
    inner: HtsLabelPhonemizer,
    singer: Option<SingerRef>,
    neutrino: PathBuf,
    neutrino_client: PathBuf,
}

impl Phonemizer for NeutrinoLabelPhonemizer {
    fn set_singer(&mut self, singer: Option<SingerRef>) -> anyhow::Result<()> {
        self.singer = singer.filter(|s| s.as_any().is::<NeutrinoSinger>());
        let Some(singer) = neutrino_singer(&self.singer) else {
            return Ok(());
        };
        self.inner.base.lang = "JPN".into();
        let base_path = match utils::resolve_base_path(&singer.singer_version()) {
            Ok(path) => path,
            Err(error) => {
                log::error!("{error}");
                return Ok(());
            }
        };
        let encoding = openutau_core::ustx::Singer::text_file_encoding(singer).encoding();
        let loaded = load_dictionary(&base_path, encoding).and_then(|mut dictionary| {
            let g2p = dictionary.build_g2p()?;
            Ok((dictionary, g2p))
        });
        match loaded {
            Ok((dictionary, g2p)) => {
                self.inner.base.dictionary = dictionary;
                self.inner.base.g2p = Some(g2p);
            }
            Err(e) => {
                log::error!("failed to load dictionary from {TABLE_FILE}: {e:#}");
                return Ok(());
            }
        }
        let paths = NeutrinoPaths::create(&base_path);
        self.neutrino = paths.neutrino;
        self.neutrino_client = paths.neutrino_client;
        process::ensure_server_started(&paths.neutrino_server, Some(process::NEUTRINO_SERVER_PORT));
        Ok(())
    }

    fn set_up(&mut self, notes: &[Vec<Note>], ctx: &PhonemizerContext) -> anyhow::Result<()> {
        let hooks = Hooks { singer: neutrino_singer(&self.singer), neutrino: &self.neutrino, neutrino_client: &self.neutrino_client };
        self.inner.set_up(&hooks, notes, ctx)
    }

    fn process(
        &mut self,
        notes: &[Note],
        _prev: Option<&Note>,
        _next: Option<&Note>,
        _prev_neighbour: Option<&Note>,
        _next_neighbour: Option<&Note>,
        _prevs: &[Note],
        _ctx: &PhonemizerContext,
    ) -> anyhow::Result<PhonemizerResult> {
        let phonemes = self.inner.result(notes[0].position)?.iter().map(|(phoneme, position)| Phoneme::new(phoneme.clone(), *position)).collect();
        Ok(PhonemizerResult { phonemes })
    }
}

#[cfg(test)]
mod tests {
    use openutau_core::api::PhonemeAttributes;

    use super::*;

    fn base() -> HtsPhonemizerBase {
        let mut dictionary = HtsDictionary::default();
        dictionary.load_conf("VOWELS=\"a,i,u,e,o,N\"\nPHONEME_CL=\"cl\"\nVOWEL_REDUCTION=\"'\"\nMACRON=\"ー\"\n");
        dictionary.load_table("か k a\nき k i\n");
        add_openutau_lyrics(&mut dictionary).unwrap();
        let g2p = dictionary.build_g2p().unwrap();
        HtsPhonemizerBase { dictionary, g2p: Some(g2p), lang: "JPN".into(), ..Default::default() }
    }

    fn note(lyric: &str) -> ScoreNote {
        ScoreNote { lyric: Some(lyric.into()), tone: 60, duration: 480, ..Default::default() }
    }

    #[test]
    fn openutau_rest_lyrics_are_added_once() {
        let base = base();

        assert_eq!(base.g2p().unwrap().query("AP"), Some(vec!["br".to_string()]));
        assert_eq!(base.g2p().unwrap().query("R"), Some(vec!["pau".to_string()]));
        let mut dictionary = base.dictionary;
        assert_eq!(add_openutau_lyrics(&mut dictionary).unwrap_err().to_string(), "An item with the same key has already been added. Key: R");
    }

    #[test]
    fn macrons_sing_the_previous_vowel() {
        let base = base();
        let mut phrase = vec![vec![note("ー")], vec![note("き")], vec![note("ー")]];

        adjust_macrons(&mut phrase, &base).unwrap();

        assert_eq!(phrase.iter().map(|g| g[0].lyric.clone().unwrap()).collect::<Vec<_>>(), vec!["ー", "き", "i"]);
        let mut unknown = vec![vec![note("xyz")], vec![note("ー")]];
        assert_eq!(adjust_macrons(&mut unknown, &base).unwrap_err().to_string(), "Value cannot be null. (Parameter 'source')");
    }

    #[test]
    fn sung_notes_mark_macron_lyrics() {
        let base = base();
        let mut note = HtsNote::new(vec!["k".into(), "a".into()], 4, 4, 1, 1, 0, 120.0, 60, false, false, "JPN", "", 0.0, 500.0, 0, 480);
        let mut rest = HtsNote::new(vec!["pau".into()], 4, 4, 1, 1, 0, 120.0, 60, false, true, "", "", 0.0, 500.0, 0, 480);

        macron_note_context(&mut note, "かー", &base.dictionary);
        macron_note_context(&mut rest, "かー", &base.dictionary);

        assert_eq!(note.lang_dependent, "1");
        assert_eq!(rest.lang_dependent, "xx");
        macron_note_context(&mut note, "か", &base.dictionary);
        assert_eq!(note.lang_dependent, "0");
    }

    #[test]
    fn timing_args_follow_the_version() {
        let paths = HtsPaths {
            hts_tmp_path: PathBuf::from("t"),
            full_score_path: PathBuf::from("t/full_score.lab"),
            mono_timing_path: PathBuf::from("t/mono_timing.lab"),
        };
        let (f0, mel, wav) = (PathBuf::from("t/h_tmp.f0"), PathBuf::from("t/h_tmp.melspec"), PathBuf::from("t/h_tmp.wav"));

        assert_eq!(
            timing_args(NeutrinoVersion::V27, &paths, &f0, &mel, &wav, "m/", -2, 4).unwrap(),
            format!("{} {} {} {} m/ -a -k -2 -d 3 -n 1 -p 4 -m -t", paths.full_score_path.display(), paths.mono_timing_path.display(), f0.display(), mel.display())
        );
        assert_eq!(
            timing_args(NeutrinoVersion::V3, &paths, &f0, &mel, &wav, "m/", 0, 4).unwrap(),
            format!(
                "\"{}\" \"{}\" \"{}\" \"{}\" \"{}\" \"m/\" --skip-f0 --skip-melspec --skip-wav -k 0 -m -t",
                paths.full_score_path.display(),
                paths.mono_timing_path.display(),
                f0.display(),
                mel.display(),
                wav.display()
            )
        );
        assert!(timing_args(NeutrinoVersion::Unsupported, &paths, &f0, &mel, &wav, "m/", 0, 4).is_none());
    }

    #[test]
    fn notes_without_a_singer_fail_on_the_missing_dictionary() {
        let mut phonemizer = NeutrinoLabelPhonemizer::default();
        let ctx = PhonemizerContext::default();
        let notes = vec![vec![Note {
            lyric: "か".into(),
            tone: 60,
            position: 0,
            duration: 480,
            phoneme_attributes: vec![PhonemeAttributes::default()],
            ..Default::default()
        }]];

        phonemizer.set_singer(None).unwrap();

        assert_eq!(phonemizer.set_up(&notes, &ctx).unwrap_err().to_string(), "Object reference not set to an instance of an object.");
        assert_eq!(phonemizer.process(&notes[0], None, None, None, None, &[], &ctx).unwrap_err().to_string(), "Part result not found");
    }
}
