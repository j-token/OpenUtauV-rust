//! `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerRefinedPhonemizer.cs` and its one subclass
//! `DiffSingerBrapaPhonemizer.cs` (`DiffSingerRefTestPhonemizer`): the duration model pipeline that
//! also merges and splits phonemes, edits each word with its neighbours and edits the timed result.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, bail};
use indexmap::IndexMap;
use once_cell::sync::OnceCell;
use openutau_core::api::{Note, Phonemizer, PhonemizerContext, PhonemizerResult};
use openutau_core::ustx::{SingerRef, USubbank};
use openutau_core::util::preferences;
use openutau_phonemizers::base::attr_at;
use openutau_phonemizers::base::machine_learning::PartResults;
use openutau_phonemizers::diffsinger_rules::brapa;
use openutau_phonemizers::diffsinger_rules::refined::{
    edit_timed_phonemes, DsPhoneme, PhonemesPerNote, RefinedReplacements,
};
use openutau_phonemizers::g2p::{self, G2p, G2pDictionary, G2pDictionaryData, G2pFallbacks, G2pRef, G2pRemapper};
use openutau_phonemizers::util::{split_whitespace_keep_empty, to_lower_invariant};
use serde_yaml::Value;

use super::base::{load_model, run_cached};
use super::{is_same_singer, stretch, PartDriver};
use crate::config::DsConfig;
use crate::speaker::SpeakerEmbedManager;
use crate::tensor::{self, NamedTensor, OnnxModel};
use crate::utils;

const DEFAULT_PAUSE: &str = "SP";
const PADDING_MS: f64 = 500.0;

/// What `DiffSingerRefTestPhonemizer` overrides, and its `[Phonemizer]` attribute.
pub(super) struct RefinedLanguage {
    pub class_name: &'static str,
    pub name: &'static str,
    pub tag: &'static str,
    pub author: &'static str,
    pub language: &'static str,
    dictionary: &'static str,
    pub code: &'static str,
    load_base_g2p: fn() -> G2pRef,
    vowels: &'static [&'static str],
    consonants: &'static [&'static str],
}

pub(super) static BRAPA: RefinedLanguage = RefinedLanguage {
    class_name: brapa::CLASS_NAME,
    name: "DiffSinger BRAPA Phonemizer",
    tag: "DIFFS BRAPA",
    author: "HAI-D",
    language: "PT",
    dictionary: brapa::DICTIONARY,
    code: brapa::LANG_CODE,
    load_base_g2p: g2p::brapa_g2p,
    vowels: brapa::VOWELS,
    consonants: brapa::CONSONANTS,
};

/// `dsdur` when it holds a `dsconfig.yaml`, else the voicebank folder.
fn root_path(location: &Path) -> PathBuf {
    let dsdur = location.join("dsdur");
    if dsdur.join("dsconfig.yaml").is_file() {
        dsdur
    } else {
        location.to_path_buf()
    }
}

/// `framesBetweenTickPos`: each position is truncated to whole frames before subtracting.
fn frames_between(ms1: f64, ms2: f64, frame_ms: f64) -> i64 {
    (ms2 / frame_ms) as i32 as i64 - (ms1 / frame_ms) as i32 as i64
}

fn parse_dictionary(text: &str) -> anyhow::Result<(G2pDictionaryData, RefinedReplacements)> {
    let doc: Value = if text.trim().is_empty() { Value::Null } else { serde_yaml::from_str(text)? };
    Ok((G2pDictionaryData::from_value(&doc), RefinedReplacements::from_value(&doc)))
}

/// `LoadG2p`: the first dictionary found (a broken one is logged and skipped), then the base G2p
/// renamed by the single replacements, with language prefixes on voicebanks with language ids.
fn load_g2p(root_path: &Path, language: &RefinedLanguage, use_lang_id: bool) -> (G2pRef, RefinedReplacements) {
    let mut builder = G2pDictionary::builder();
    let mut replacements = RefinedReplacements::default();
    let mut phoneme_symbols: HashMap<String, bool> = HashMap::new();
    for name in [language.dictionary, "dsdict.yaml"] {
        let path = root_path.join(name);
        if !path.is_file() {
            continue;
        }
        match utils::read_utf8(&path).and_then(|text| parse_dictionary(&text)) {
            Ok((data, parsed)) => {
                builder.load_data(&data);
                replacements = parsed;
                for symbol in &data.symbols {
                    phoneme_symbols.insert(symbol.symbol.trim().to_string(), true);
                }
            }
            Err(e) => log::error!("Failed to load {}: {e:#}", path.display()),
        }
        break;
    }
    builder.add_symbol("SP", true).add_symbol("AP", true);
    let dictionary: G2pRef = Arc::new(builder.build());

    let base_g2p = (language.load_base_g2p)();
    for vowel in language.vowels {
        phoneme_symbols.insert(vowel.to_string(), true);
    }
    for consonant in language.consonants {
        phoneme_symbols.insert(consonant.to_string(), false);
    }
    if use_lang_id {
        replacements.add_language_prefix(language.code, language.vowels.iter().chain(language.consonants).copied());
    }
    for (from, to) in &replacements.single {
        if base_g2p.is_valid_symbol(to) {
            phoneme_symbols.insert(from.clone(), base_g2p.is_vowel(to));
        }
    }
    let single: HashMap<String, String> = replacements.single.clone().into_iter().collect();
    let remapper: G2pRef = Arc::new(G2pRemapper::new(base_g2p, phoneme_symbols, single, None));
    (Arc::new(G2pFallbacks::new(vec![dictionary, remapper])), replacements)
}

/// The models and dictionaries `SetSinger` loads.
struct RefinedModel {
    singer: SingerRef,
    root_path: PathBuf,
    config: DsConfig,
    language_ids: HashMap<String, i64>,
    phoneme_tokens: IndexMap<String, i64>,
    g2p: G2pRef,
    replacements: RefinedReplacements,
    linguistic_hash: u64,
    linguistic_model: OnnxModel,
    duration_hash: u64,
    duration_model: OnnxModel,
    speaker_embed_manager: OnceCell<SpeakerEmbedManager>,
}

impl RefinedModel {
    /// `_executeSetSinger`: a voicebank that fails to load is logged and leaves no model.
    fn load(singer: SingerRef, language: &RefinedLanguage) -> anyhow::Result<Option<RefinedModel>> {
        let location = singer.location();
        if location.is_empty() {
            log::error!("Singer location is null");
            return Ok(None);
        }
        let root_path = root_path(Path::new(&location));

        let config_path = root_path.join("dsconfig.yaml");
        let config = match utils::read_utf8(&config_path).and_then(|text| DsConfig::parse(&text)) {
            Ok(config) => config,
            Err(e) => {
                log::error!("failed to load dsconfig from {}: {e:#}", config_path.display());
                return Ok(None);
            }
        };
        let mut language_ids = HashMap::new();
        if config.use_lang_id {
            let Some(languages) = &config.languages else {
                log::error!("\"languages\" field is not specified in dsconfig.yaml");
                return Ok(None);
            };
            let path = root_path.join(languages);
            match utils::load_language_ids(&path) {
                Ok(ids) => language_ids = ids,
                Err(e) => {
                    log::error!("failed to load language id from {}: {e:#}", path.display());
                    return Ok(None);
                }
            }
        }
        let (g2p, replacements) = load_g2p(&root_path, language, config.use_lang_id);
        let Some(phonemes) = &config.phonemes else {
            bail!("Configuration key \"phonemes\" is null.");
        };
        let phonemes_path = root_path.join(phonemes);
        let phoneme_tokens = match utils::load_phonemes(&phonemes_path) {
            Ok(tokens) => tokens,
            Err(e) => {
                log::error!("failed to load phonemes from {}: {e:#}", phonemes_path.display());
                return Ok(None);
            }
        };
        let models = load_model(&root_path, config.linguistic.as_deref())
            .and_then(|linguistic| Ok((linguistic, load_model(&root_path, config.dur.as_deref())?)));
        let ((linguistic_hash, linguistic_model), (duration_hash, duration_model)) = match models {
            Ok(models) => models,
            Err(e) => {
                log::error!("{e:#}");
                return Ok(None);
            }
        };
        Ok(Some(RefinedModel {
            singer,
            root_path,
            config,
            language_ids,
            phoneme_tokens,
            g2p,
            replacements,
            linguistic_hash,
            linguistic_model,
            duration_hash,
            duration_model,
            speaker_embed_manager: OnceCell::new(),
        }))
    }

    fn is_valid_phoneme(&self, phoneme: &str) -> bool {
        self.g2p.is_valid_symbol(phoneme) && self.phoneme_tokens.contains_key(phoneme)
    }

    /// `ValidatePhoneme`.
    fn validate_phoneme(&self, phoneme: &str, language_code: &str) -> Option<String> {
        if self.is_valid_phoneme(phoneme) {
            return Some(phoneme.to_string());
        }
        if !language_code.is_empty() {
            let with_language = format!("{language_code}/{phoneme}");
            if self.is_valid_phoneme(&with_language) {
                return Some(with_language);
            }
        }
        if !matches!(phoneme, "+" | "-" | "+*" | "+~" | "R") {
            log::error!("Phoneme \"{phoneme}\" isn't supported by the model. Skipping...");
        }
        None
    }

    fn parse_phonetic_hint(&self, hint: &str, language_code: &str) -> Vec<String> {
        split_whitespace_keep_empty(hint).into_iter().filter_map(|part| self.validate_phoneme(part, language_code)).collect()
    }

    /// `GetSymbols`: the phonetic hint, else the dictionary entry of the lyric (as typed, then in lower
    /// case), else the lyric read as a phonetic hint.
    fn symbols(&self, note: &Note, language_code: &str) -> Vec<String> {
        if let Some(hint) = note.phonetic_hint.as_deref().filter(|h| !h.is_empty()) {
            return self.parse_phonetic_hint(hint, language_code);
        }
        if let Some(symbols) = self.g2p.query(&note.lyric).or_else(|| self.g2p.query(&to_lower_invariant(&note.lyric))) {
            return symbols;
        }
        self.parse_phonetic_hint(&note.lyric, language_code)
    }

    /// `GetSpeakerAtIndex`.
    fn speaker_at_index(&self, subbanks: &[Arc<USubbank>], note: &Note, index: i32) -> anyhow::Result<String> {
        let color = attr_at(note, index).voice_color;
        let has_color = |subbank: &&Arc<USubbank>| color.as_deref() == Some(subbank.color.as_str());
        let speaker = subbanks
            .iter()
            .find(|subbank| has_color(subbank) && subbank.tone_set.contains(&note.tone))
            .or_else(|| subbanks.iter().find(has_color))
            .or_else(|| subbanks.first());
        match speaker {
            Some(subbank) => Ok(subbank.suffix.clone()),
            None => bail!(
                "No subbanks defined for singer \"{}\". Please check the singer's configuration.",
                self.singer.name()
            ),
        }
    }

    fn speaker_embed_manager(&self) -> &SpeakerEmbedManager {
        self.speaker_embed_manager.get_or_init(|| SpeakerEmbedManager::new(&self.config, &self.root_path))
    }

    fn tokenize(&self, phoneme: &str) -> anyhow::Result<i64> {
        self.phoneme_tokens.get(phoneme).copied().ok_or_else(|| {
            let phonemes = self.root_path.join(self.config.phonemes.as_deref().unwrap_or_default());
            anyhow!("Phoneme \"{phoneme}\" isn't supported by timing model. Please check {}", phonemes.display())
        })
    }

    /// `ProcessWord`.
    fn process_word(
        &self,
        language: &RefinedLanguage,
        notes: &[Note],
        symbols: &[String],
        subbanks: &[Arc<USubbank>],
    ) -> anyhow::Result<Vec<PhonemesPerNote>> {
        let symbols = self.replacements.apply(symbols, notes);
        let speakers = (0..symbols.len())
            .map(|index| self.speaker_at_index(subbanks, &notes[0], index as i32))
            .collect::<anyhow::Result<Vec<String>>>()?;
        split_word(self.g2p.as_ref(), language.dictionary, notes, symbols, speakers)
    }

    /// `ProcessPart`.
    fn process_part(
        &self,
        language: &RefinedLanguage,
        phrase: &[Vec<Note>],
        ctx: &PhonemizerContext,
        results: &mut PartResults,
    ) -> anyhow::Result<()> {
        let frame_ms = self.config.frame_ms() as f64;
        let use_cache = preferences::get().diff_singer_tensor_cache;
        let subbanks = self.singer.subbanks();
        let first_note = &phrase[0][0];
        let last_note = phrase.last().and_then(|word| word.last()).expect("phrases are not empty");

        let mut phrase_phonemes = vec![PhonemesPerNote {
            position: -1,
            tone: first_note.tone,
            phonemes: vec![DsPhoneme::new(DEFAULT_PAUSE, self.speaker_at_index(&subbanks, first_note, 0)?)],
        }];
        let mut note_ph_index = vec![1usize];
        let mut word_found = vec![false; phrase.len()];
        let mut words = Vec::with_capacity(phrase.len());
        for (word_index, word) in phrase.iter().enumerate() {
            let mut symbols = self.symbols(&word[0], language.code);
            word_found[word_index] = !symbols.is_empty();
            if symbols.is_empty() {
                symbols = vec![DEFAULT_PAUSE.into()];
            }
            words.push(self.process_word(language, word, &symbols, &subbanks)?);
        }
        for (word_index, word) in phrase.iter().enumerate() {
            let word_phonemes = if word_found[word_index] {
                let next = words.get(word_index + 1).filter(|_| word_found[word_index + 1]).map(Vec::as_slice);
                brapa::edit_phonemes_for_word(&words[word_index], word, next, &self.replacements)
            } else {
                words[word_index].clone()
            };
            let phoneme_count: usize = word_phonemes.iter().map(|n| n.phonemes.len()).sum();
            let mut word_phonemes = word_phonemes.into_iter();
            let leading = word_phonemes.next().expect("a word starts with its leading consonants");
            phrase_phonemes.last_mut().unwrap().phonemes.extend(leading.phonemes);
            phrase_phonemes.extend(word_phonemes);
            note_ph_index.push(note_ph_index.last().unwrap() + phoneme_count);
        }
        phrase_phonemes.push(PhonemesPerNote { position: last_note.end(), tone: last_note.tone, phonemes: Vec::new() });
        phrase_phonemes[0].position = ctx.ms_to_tick(ctx.tick_to_ms(phrase_phonemes[1].position) - PADDING_MS);

        let phones: Vec<&DsPhoneme> = phrase_phonemes.iter().flat_map(|n| &n.phonemes).collect();
        let tokens = phones.iter().map(|p| self.tokenize(&p.symbol)).collect::<anyhow::Result<Vec<i64>>>()?;
        let word_div: Vec<i64> = phrase_phonemes[..phrase_phonemes.len() - 1].iter().map(|n| n.phonemes.len() as i64).collect();
        let word_dur: Vec<i64> = phrase_phonemes
            .windows(2)
            .map(|pair| frames_between(ctx.tick_to_ms(pair[0].position), ctx.tick_to_ms(pair[1].position), frame_ms))
            .collect();
        let word_div = NamedTensor::int64_row("word_div", word_div);
        let word_dur = NamedTensor::int64_row("word_dur", word_dur);

        let mut linguistic_inputs = vec![NamedTensor::int64_row("tokens", tokens), word_div.clone(), word_dur.clone()];
        if self.config.use_lang_id {
            let language_ids = phones
                .iter()
                .map(|p| self.language_ids.get(utils::phoneme_language(&p.symbol)).copied().unwrap_or(0))
                .collect();
            linguistic_inputs.push(NamedTensor::int64_row("languages", language_ids));
        }
        let linguistic_outputs = run_cached(&self.linguistic_model, self.linguistic_hash, &linguistic_inputs, use_cache)?;
        let encoder_out = tensor::find(&linguistic_outputs, "encoder_out")?.clone();
        let x_masks = tensor::find(&linguistic_outputs, "x_masks")?.clone();

        let ph_midi = phrase_phonemes.iter().flat_map(|n| std::iter::repeat_n(n.tone as i64, n.phonemes.len())).collect();
        let mut duration_inputs = vec![encoder_out, x_masks, NamedTensor::int64_row("ph_midi", ph_midi)];
        let feed_word_inputs = match self.config.dur_type.as_deref() {
            Some("rel") => true,
            None | Some("") => self.duration_model.input_names().iter().any(|name| name == "word_div"),
            Some(_) => false,
        };
        if feed_word_inputs {
            duration_inputs.push(word_div);
            duration_inputs.push(word_dur);
        }
        if self.config.speakers.is_some() {
            let speakers: Vec<String> = phones.iter().map(|p| p.speaker.clone()).collect();
            duration_inputs.push(self.speaker_embed_manager().phrase_speaker_embed_by_phone("spk_embed", &speakers)?);
        }
        let duration_outputs = run_cached(&self.duration_model, self.duration_hash, &duration_inputs, use_cache)?;
        let duration_frames: Vec<f64> = duration_outputs
            .first()
            .ok_or_else(|| anyhow!("The duration model returned no output."))?
            .as_float()?
            .iter()
            .map(|&d| d as f64)
            .collect();
        if duration_frames.len() < phones.len() {
            bail!("The duration model returned {} durations for {} phonemes.", duration_frames.len(), phones.len());
        }

        let mut align_points = Vec::with_capacity(phrase_phonemes.len() - 1);
        let mut phoneme_index = 0;
        for (current, next) in phrase_phonemes.iter().zip(&phrase_phonemes[1..]) {
            phoneme_index += current.phonemes.len();
            align_points.push((phoneme_index, ctx.tick_to_ms(next.position)));
        }
        let mut positions = stretch(&duration_frames[1..align_points[0].0], frame_ms, align_points[0].1);
        for (current, next) in align_points.iter().zip(&align_points[1..]) {
            let group = &duration_frames[current.0..next.0];
            let ratio = (next.1 - current.1) / group.iter().sum::<f64>();
            positions.extend(stretch(group, ratio, next.1));
        }

        let mut timed: HashMap<i32, Vec<(String, i32)>> = HashMap::new();
        for (word_index, word) in phrase.iter().enumerate() {
            if !word_found[word_index] || word[0].lyric.starts_with('+') {
                continue;
            }
            let note_ms = ctx.tick_to_ms(word[0].position);
            let note_phonemes: Vec<(String, i32)> = (note_ph_index[word_index]..note_ph_index[word_index + 1])
                .filter(|&ph_index| !phones[ph_index].symbol.is_empty())
                .map(|ph_index| {
                    (phones[ph_index].symbol.clone(), ctx.time_axis.ticks_between_ms_pos(note_ms, positions[ph_index - 1]))
                })
                .collect();
            if !note_phonemes.is_empty() {
                timed.insert(word[0].position, note_phonemes);
            }
        }

        for (word_index, word) in phrase.iter().enumerate() {
            if !word_found[word_index] || word[0].lyric.starts_with('+') {
                continue;
            }
            let position = word[0].position;
            let Some(note_phonemes) = timed.get(&position) else {
                continue;
            };
            let word_end = position + word.iter().map(|n| n.duration).sum::<i32>();
            let word_dur_ms = ctx.time_axis.ms_between_tick_pos(position as f64, word_end as f64) as i32;
            let next_first_phoneme_dur_ms = phrase.get(word_index + 1).and_then(|next_word| {
                let next_position = next_word[0].position;
                let (_, offset) = timed.get(&next_position)?.first()?;
                Some(ctx.time_axis.ms_between_tick_pos(next_position as f64, (next_position + offset) as f64) as i32)
            });
            let edited = edit_timed_phonemes(
                note_phonemes.clone(),
                word_dur_ms,
                next_first_phoneme_dur_ms,
                |tick| ctx.time_axis.tick_pos_to_ms_pos(tick),
                |symbol, duration_ms| {
                    brapa::apply_duration_based_replacements(symbol, duration_ms, &word[0], &self.replacements, |p| {
                        self.is_valid_phoneme(p)
                    })
                },
            );
            results.phonemes.insert(position, edited);
        }
        Ok(())
    }
}

/// The rest of `ProcessWord`: every symbol needs a type; a vowel (or the glide in front of it after
/// a consonant) starts the next note, and vowel extension notes ("+~", "+*") take no phonemes.
fn split_word(
    g2p: &dyn G2p,
    dictionary: &str,
    notes: &[Note],
    symbols: Vec<String>,
    speakers: Vec<String>,
) -> anyhow::Result<Vec<PhonemesPerNote>> {
    if let Some(symbol) = symbols.iter().find(|s| !g2p.is_valid_symbol(s)) {
        bail!("Type definition of symbol \"{symbol}\" not found. Consider adding it to {dictionary} of the phonemizer.");
    }
    let is_vowel: Vec<bool> = symbols.iter().map(|s| g2p.is_vowel(s)).collect();
    let is_glide: Vec<bool> = symbols.iter().map(|s| g2p.is_glide(s)).collect();
    let non_extension_notes: Vec<&Note> =
        notes.iter().filter(|n| !n.lyric.starts_with("+~") && !n.lyric.starts_with("+*")).collect();

    let mut is_start = vec![false; symbols.len()];
    if !is_vowel.iter().any(|&v| v) {
        is_start[0] = true;
    }
    for i in 0..symbols.len() {
        if is_vowel[i] {
            if i >= 2 && is_glide[i - 1] && !is_vowel[i - 2] {
                is_start[i - 1] = true;
            } else {
                is_start[i] = true;
            }
        }
    }

    let mut word_phonemes = vec![PhonemesPerNote { position: -1, tone: notes[0].tone, phonemes: Vec::new() }];
    let mut note_index = 0;
    for ((symbol, speaker), starts_note) in symbols.into_iter().zip(speakers).zip(is_start) {
        if starts_note && note_index < non_extension_notes.len() {
            let note = non_extension_notes[note_index];
            word_phonemes.push(PhonemesPerNote { position: note.position, tone: note.tone, phonemes: Vec::new() });
            note_index += 1;
        }
        word_phonemes.last_mut().unwrap().phonemes.push(DsPhoneme { symbol, speaker });
    }
    Ok(word_phonemes)
}

/// A DiffSinger refined phonemizer.
pub struct DiffSingerRefinedPhonemizer {
    language: &'static RefinedLanguage,
    singer: Option<SingerRef>,
    model: Option<RefinedModel>,
    driver: PartDriver,
}

impl DiffSingerRefinedPhonemizer {
    pub(super) fn new(language: &'static RefinedLanguage) -> DiffSingerRefinedPhonemizer {
        DiffSingerRefinedPhonemizer { language, singer: None, model: None, driver: PartDriver::default() }
    }
}

impl Phonemizer for DiffSingerRefinedPhonemizer {
    fn set_singer(&mut self, singer: Option<SingerRef>) -> anyhow::Result<()> {
        if self.model.is_some() && is_same_singer(&self.singer, &singer) {
            return Ok(());
        }
        self.model = None;
        let Some(singer) = singer else {
            return Ok(());
        };
        self.singer = Some(singer.clone());
        self.model = RefinedModel::load(singer, self.language)?;
        Ok(())
    }

    fn set_up(&mut self, groups: &[Vec<Note>], ctx: &PhonemizerContext) -> anyhow::Result<()> {
        self.driver.reset();
        if groups.is_empty() {
            return Ok(());
        }
        let language = self.language;
        let model = self.model.as_ref();
        self.driver.process_phrases(groups, |phrase, results| match model {
            Some(model) => model.process_part(language, phrase, ctx, results),
            None => bail!("The phonemizer has no singer loaded."),
        });
        Ok(())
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
        self.driver.result(notes)
    }

    fn clean_up(&mut self) {
        self.driver.results = PartResults::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn note(lyric: &str, position: i32) -> Note {
        Note { lyric: lyric.into(), position, duration: 480, tone: 60, ..Default::default() }
    }

    #[test]
    fn the_root_is_dsdur_only_when_it_holds_a_config() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("dsdur")).unwrap();

        assert_eq!(root_path(dir.path()), dir.path());
        std::fs::write(dir.path().join("dsdur").join("dsconfig.yaml"), "").unwrap();
        assert_eq!(root_path(dir.path()), dir.path().join("dsdur"));
    }

    #[test]
    fn frames_between_truncates_each_position_first() {
        assert_eq!(frames_between(10.0, 30.0, 11.6), 2);
        assert_eq!(frames_between(5.0, 17.0, 11.6), 1);
        assert_eq!(frames_between(-20.0, 0.0, 11.6), 1);
    }

    #[test]
    fn a_broken_dictionary_is_logged_and_the_base_g2p_still_answers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("dsdict-brapa.yaml"), "symbols: [").unwrap();
        std::fs::write(dir.path().join("dsdict.yaml"), "symbols:\n- {symbol: zz, type: vowel}\n").unwrap();

        let (g2p, replacements) = load_g2p(dir.path(), &BRAPA, false);

        assert!(!g2p.is_valid_symbol("zz"));
        assert!(g2p.is_vowel("SP"));
        assert!(g2p.is_valid_symbol("s9") && !g2p.is_vowel("s9"));
        assert_eq!(replacements, RefinedReplacements::default());
    }

    #[test]
    fn language_ids_prefix_the_base_symbols_and_the_dictionary_replacements_win() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("dsdict.yaml"),
            "symbols:\n- {symbol: ah, type: vowel}\n- {symbol: pt/s, type: fricative}\nreplacements:\n- {from: a, to: ah}\n- {from: [s, a], to: sa}\n",
        )
        .unwrap();

        let (_, plain) = load_g2p(dir.path(), &BRAPA, false);
        let (g2p, prefixed) = load_g2p(dir.path(), &BRAPA, true);

        assert_eq!(plain.replacement("s"), "s");
        assert_eq!(prefixed.replacement("s"), "pt/s");
        assert_eq!(prefixed.replacement("a"), "ah");
        assert_eq!(prefixed.merge.get("pt/s|pt/a").map(String::as_str), Some("sa"));
        assert!(g2p.is_valid_symbol("pt/s") && g2p.is_valid_symbol("ah"));
    }

    #[test]
    fn words_split_at_vowels_and_name_the_dictionary_for_untyped_symbols() {
        let mut builder = G2pDictionary::builder();
        for (symbol, symbol_type) in [("k", "stop"), ("a", "vowel"), ("i", "vowel")] {
            builder.add_symbol_type(symbol, symbol_type);
        }
        let g2p = builder.build();
        let notes = [note("kai", 0), note("+~", 480), note("+", 960)];

        let word = split_word(&g2p, "dsdict-brapa.yaml", &notes, strings(&["k", "a", "i"]), strings(&["", "", ""])).unwrap();
        let error =
            split_word(&g2p, "dsdict-brapa.yaml", &notes, strings(&["x"]), strings(&[""])).unwrap_err().to_string();

        let layout: Vec<(i32, Vec<&str>)> =
            word.iter().map(|n| (n.position, n.phonemes.iter().map(|p| p.symbol.as_str()).collect())).collect();
        assert_eq!(layout, [(-1, vec!["k"]), (0, vec!["a"]), (960, vec!["i"])]);
        assert_eq!(
            error,
            "Type definition of symbol \"x\" not found. Consider adding it to dsdict-brapa.yaml of the phonemizer."
        );
    }
}
