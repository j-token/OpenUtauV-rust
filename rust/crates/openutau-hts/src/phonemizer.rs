//! C# `HTSLabelPhonemizer`: the notes of a sentence are written as a full-context score between
//! one bar of pau at each end, an engine times it, and the timing is aligned back to the notes.

use std::collections::HashMap;
use std::path::PathBuf;

use openutau_core::api::{Note, PhonemeAttributes, PhonemizerContext};
use openutau_core::util::path_manager::PathManager;
use openutau_core::util::TimeAxis;
use openutau_phonemizers::g2p::G2pRef;

use crate::context::{align_timing_positions, build_aligned_note_timing_result, build_note, note_to_phonemes, HtsNote, HtsPhoneme, HtsSentence};
use crate::dictionary::HtsDictionary;
use crate::label::load_labels;
use crate::renderer::{bar_length_ms, write_lines};
use crate::util::{read_lines, read_text, split_whitespace_keep_empty, HashWriter};

pub fn null_reference() -> anyhow::Error {
    anyhow::anyhow!("Object reference not set to an instance of an object.")
}

/// A C# `Phonemizer.Note`: notes split from a too short group have no lyric.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreNote {
    pub lyric: Option<String>,
    pub phonetic_hint: Option<String>,
    pub tone: i32,
    pub position: i32,
    pub duration: i32,
    pub phoneme_attributes: Vec<PhonemeAttributes>,
}

impl ScoreNote {
    pub fn lyric(&self) -> anyhow::Result<&str> {
        self.lyric.as_deref().ok_or_else(null_reference)
    }
}

impl From<&Note> for ScoreNote {
    fn from(note: &Note) -> Self {
        ScoreNote {
            lyric: Some(note.lyric.clone()),
            phonetic_hint: note.phonetic_hint.clone(),
            tone: note.tone,
            position: note.position,
            duration: note.duration,
            phoneme_attributes: note.phoneme_attributes.clone(),
        }
    }
}

/// The files of one sentence under the cache folder.
#[derive(Clone, Debug)]
pub struct HtsPaths {
    pub hts_tmp_path: PathBuf,
    pub full_score_path: PathBuf,
    pub mono_timing_path: PathBuf,
}

impl HtsPaths {
    pub fn new(hash: u64) -> Self {
        let hts_tmp_path = PathManager::inst().cache_path.join(format!("lab-{hash:016x}_htstemp"));
        HtsPaths { full_score_path: hts_tmp_path.join("full_score.lab"), mono_timing_path: hts_tmp_path.join("mono_timing.lab"), hts_tmp_path }
    }
}

/// The overridable parts of `HTSLabelPhonemizer`.
pub trait HtsPhonemizerHooks {
    fn phrase_adjustments(&self, _phrase: &mut [Vec<ScoreNote>], _base: &HtsPhonemizerBase) -> anyhow::Result<()> {
        Ok(())
    }

    fn note_context(&self, note: &mut HtsNote, score_note: &ScoreNote, base: &HtsPhonemizerBase) -> anyhow::Result<()>;

    fn phoneme_context(&self, phonemes: &mut [HtsPhoneme], notes: &[ScoreNote], base: &HtsPhonemizerBase) -> anyhow::Result<()>;

    /// Runs the engine on `paths.full_score_path` to write `paths.mono_timing_path`.
    fn send_score(&self, phrase: &[Vec<ScoreNote>], paths: &HtsPaths, ctx: &PhonemizerContext) -> anyhow::Result<()>;
}

/// The dictionary state of `HTSLabelPhonemizer`, set when the singer is.
pub struct HtsPhonemizerBase {
    pub dictionary: HtsDictionary,
    pub g2p: Option<G2pRef>,
    pub lang: String,
    pub key: i32,
    pub resolution: i32,
}

impl Default for HtsPhonemizerBase {
    fn default() -> Self {
        HtsPhonemizerBase { dictionary: HtsDictionary::default(), g2p: None, lang: String::new(), key: 0, resolution: 480 }
    }
}

/// `IsSyllableVowelExtensionNote` of the phonemizer.
pub fn is_syllable_vowel_extension(note: &ScoreNote) -> anyhow::Result<bool> {
    let lyric = note.lyric()?;
    Ok(lyric.starts_with("+~") || lyric.starts_with("+*"))
}

/// `HashPhraseGroups`: the cache key of a sentence.
pub fn hash_phrase_groups(phrase: &[Vec<ScoreNote>], parent_tone_shift: i32) -> anyhow::Result<u64> {
    let mut writer = HashWriter::default();
    writer.string("OpenUtau.Api.Phonemizer+Note[][]");
    for group in phrase {
        let note = &group[0];
        writer.string(note.lyric()?);
        if let Some(hint) = &note.phonetic_hint {
            writer.string(&format!("[{hint}]"));
        }
        let tone_shift = note.phoneme_attributes.iter().find(|a| a.index == 0).and_then(|a| a.tone_shift);
        writer.i32(tone_shift.unwrap_or(parent_tone_shift));
        writer.i32(note.position);
        writer.i32(note.duration);
    }
    Ok(writer.digest())
}

impl HtsPhonemizerBase {
    pub fn g2p(&self) -> anyhow::Result<&G2pRef> {
        self.g2p.as_ref().ok_or_else(null_reference)
    }

    fn is_vowel(&self, symbol: &str) -> anyhow::Result<bool> {
        Ok(self.g2p()?.is_vowel(symbol))
    }

    /// `GetSymbols`: the phonetic hint, else the dictionary, else the valid symbols of the lyric,
    /// else pau.
    fn symbols(&self, note: &ScoreNote) -> anyhow::Result<Vec<String>> {
        let g2p = self.g2p()?;
        let valid = |text: &str| -> Vec<String> { split_whitespace_keep_empty(text).into_iter().filter(|s| g2p.is_valid_symbol(s)).map(String::from).collect() };
        if let Some(hint) = note.phonetic_hint.as_deref().filter(|h| !h.is_empty()) {
            return Ok(valid(hint));
        }
        let lyric = note.lyric()?;
        if let Some(symbols) = g2p.query(lyric) {
            return Ok(symbols);
        }
        let symbols = valid(lyric);
        if !symbols.is_empty() {
            return Ok(symbols);
        }
        Ok(vec!["pau".into()])
    }

    fn vowel_ids(&self, symbols: &[String]) -> anyhow::Result<Vec<usize>> {
        let mut ids = Vec::new();
        for (i, symbol) in symbols.iter().enumerate() {
            if self.is_vowel(symbol)? {
                ids.push(i);
            }
        }
        Ok(ids)
    }

    /// `ApplyExtensions`: each extension note that is not a vowel extension takes the next syllable.
    fn apply_extensions(&self, symbols: &[String], notes: &[ScoreNote]) -> anyhow::Result<Vec<String>> {
        let mut vowel_ids = self.vowel_ids(symbols)?;
        if vowel_ids.is_empty() {
            vowel_ids.push(symbols.len() - 1);
        }
        let mut result: Vec<String> = symbols[..=vowel_ids[0]].to_vec();
        let mut last_vowel = 0;
        let mut i = 1;
        while i < notes.len() && last_vowel + 1 < vowel_ids.len() {
            if !is_syllable_vowel_extension(&notes[i])? {
                let prev_vowel = vowel_ids[last_vowel];
                last_vowel += 1;
                result.extend_from_slice(&symbols[prev_vowel + 1..=vowel_ids[last_vowel]]);
            } else {
                result.push(symbols[vowel_ids[last_vowel]].clone());
            }
            i += 1;
        }
        result.extend_from_slice(&symbols[vowel_ids[last_vowel] + 1..]);
        Ok(result)
    }

    /// `HandleNotEnoughNotes`: the last note is split evenly (in 15 tick steps) into new notes.
    fn handle_not_enough_notes(notes: &[ScoreNote], vowel_count: usize) -> Vec<ScoreNote> {
        let mut result: Vec<ScoreNote> = notes[..notes.len() - 1].to_vec();
        let last = &notes[notes.len() - 1];
        let mut position = last.position;
        let to_split = (vowel_count - result.len()) as i32;
        let duration = last.duration / to_split / 15 * 15;
        for i in 0..to_split {
            let final_duration = if i != to_split - 1 { duration } else { last.duration - duration * (to_split - 1) };
            result.push(ScoreNote { position, duration: final_duration, tone: last.tone, phoneme_attributes: last.phoneme_attributes.clone(), ..Default::default() });
            position += final_duration;
        }
        result
    }

    /// `HandleExcessNotes`: the notes past the last syllable merge into it.
    fn handle_excess_notes(notes: &[ScoreNote], vowel_count: usize) -> Vec<ScoreNote> {
        let mut result: Vec<ScoreNote> = notes[..vowel_count - 1].to_vec();
        let last = &notes[vowel_count - 1];
        result.push(ScoreNote { duration: notes[vowel_count - 1..].iter().map(|n| n.duration).sum(), ..last.clone() });
        result
    }

    fn make_note(&self, hooks: &dyn HtsPhonemizerHooks, symbols: Vec<String>, group: &[ScoreNote], start_tick: i32, axis: &TimeAxis) -> anyhow::Result<HtsNote> {
        let first = &group[0];
        let last = &group[group.len() - 1];
        let is_slur = is_syllable_vowel_extension(first)?;
        let mut note = build_note(symbols, first.tone, is_slur, &self.lang, self.key, axis, first.position, last.position + last.duration, start_tick, 0, |s| {
            self.dictionary.is_pause_like(s)
        });
        hooks.note_context(&mut note, first, self)?;
        Ok(note)
    }

    /// `MakeSyllables`: one note per syllable, each starting at a vowel.
    fn make_syllables(&self, hooks: &dyn HtsPhonemizerHooks, input: &[ScoreNote], start_tick: i32, axis: &TimeAxis) -> anyhow::Result<Vec<HtsNote>> {
        let mut symbols = self.symbols(&input[0])?;
        if symbols.is_empty() {
            symbols = vec![String::new()];
        }
        let symbols = self.apply_extensions(&symbols, input)?;
        let mut vowel_ids = self.vowel_ids(&symbols)?;
        if vowel_ids.is_empty() {
            vowel_ids.push(symbols.len() - 1);
        }
        let notes = match input.len().cmp(&vowel_ids.len()) {
            std::cmp::Ordering::Less => Self::handle_not_enough_notes(input, vowel_ids.len()),
            std::cmp::Ordering::Greater => Self::handle_excess_notes(input, vowel_ids.len()),
            std::cmp::Ordering::Equal => input.to_vec(),
        };

        let mut syllables: Vec<(Vec<String>, &ScoreNote)> = Vec::with_capacity(vowel_ids.len());
        syllables.push((symbols[..=vowel_ids[0]].to_vec(), &notes[0]));
        let mut consonants = Vec::new();
        for (i, symbol) in symbols.iter().enumerate().skip(vowel_ids[0] + 1) {
            if !vowel_ids.contains(&i) {
                consonants.push(symbol.clone());
            } else {
                consonants.push(symbol.clone());
                syllables.push((std::mem::take(&mut consonants), &notes[syllables.len()]));
            }
        }
        syllables.last_mut().expect("the first syllable").0.extend(consonants);
        syllables.into_iter().map(|(symbols, note)| self.make_note(hooks, symbols, std::slice::from_ref(note), start_tick, axis)).collect()
    }
}

/// `HTSLabelPhonemizer`: the timing of every sentence, by the position of its notes.
#[derive(Default)]
pub struct HtsLabelPhonemizer {
    pub base: HtsPhonemizerBase,
    part_result: HashMap<i32, Vec<(String, i32)>>,
}

impl HtsLabelPhonemizer {
    /// `SetUp`: notes are split into sentences where they do not touch, and each is processed.
    pub fn set_up(&mut self, hooks: &dyn HtsPhonemizerHooks, groups: &[Vec<Note>], ctx: &PhonemizerContext) -> anyhow::Result<()> {
        let Some(first) = groups.first() else {
            return Ok(());
        };
        let mut phrase: Vec<Vec<ScoreNote>> = vec![first.iter().map(ScoreNote::from).collect()];
        for pair in groups.windows(2) {
            let prev = &pair[0][pair[0].len() - 1];
            let group: Vec<ScoreNote> = pair[1].iter().map(ScoreNote::from).collect();
            if prev.position + prev.duration == pair[1][0].position {
                phrase.push(group);
            } else {
                self.process_part(hooks, std::mem::replace(&mut phrase, vec![group]), ctx)?;
            }
        }
        self.process_part(hooks, phrase, ctx)
    }

    /// `ProcessPart`.
    pub fn process_part(&mut self, hooks: &dyn HtsPhonemizerHooks, mut phrase: Vec<Vec<ScoreNote>>, ctx: &PhonemizerContext) -> anyhow::Result<()> {
        let paths = HtsPaths::new(hash_phrase_groups(&phrase, ctx.parent_tone_shift())?);
        hooks.phrase_adjustments(&mut phrase, &self.base)?;
        let (sentence, note_ph_index, align_points, bar_ms_start) = self.build_sentence(hooks, &phrase, &ctx.time_axis)?;

        std::fs::create_dir_all(&paths.hts_tmp_path)?;
        write_lines(&paths.full_score_path, sentence.dump_all())?;

        hooks.send_score(&phrase, &paths, ctx)?;
        if !paths.mono_timing_path.exists() {
            log::error!("File not found.:{}", paths.mono_timing_path.display());
            return Ok(());
        }
        let text = read_text(&paths.mono_timing_path, encoding_rs::UTF_8)?;
        let labels = load_labels(&read_lines(&text))?;
        let mut durations: Vec<f64> =
            labels.iter().skip(1).take(labels.len().saturating_sub(2)).map(|l| (l.end_time - l.start_time) as f64 / 10000.0).collect();
        let (Some(&first), Some(&last)) = (durations.first(), durations.last()) else {
            anyhow::bail!("Index was out of range. Must be non-negative and less than the size of the collection.");
        };
        durations.insert(0, first);
        durations.push(last);
        let positions = align_timing_positions(&durations, &align_points);

        let axis = &ctx.time_axis;
        let symbols: Vec<String> = sentence.phonemes.iter().map(|p| p.symbol.clone()).collect();
        for (i, group) in phrase.iter().enumerate() {
            if group[0].lyric()?.starts_with('+') {
                continue;
            }
            let note_pos = axis.tick_pos_to_ms_pos(group[0].position as f64) + bar_ms_start as f64;
            let result = build_aligned_note_timing_result(&symbols, note_ph_index[i], note_ph_index[i + 1], &positions, note_pos, |a, b| {
                axis.ticks_between_ms_pos(a, b)
            });
            self.part_result.insert(group[0].position, result);
        }
        Ok(())
    }

    /// The sentence of `phrase` with the phoneme index each group starts at, the alignment
    /// points of its syllables, and the head padding in ms.
    #[allow(clippy::type_complexity)]
    pub fn build_sentence(&self, hooks: &dyn HtsPhonemizerHooks, phrase: &[Vec<ScoreNote>], axis: &TimeAxis) -> anyhow::Result<(HtsSentence, Vec<i32>, Vec<(i32, f64)>, i32)> {
        let base = &self.base;
        let kind_of = |s: &str| base.dictionary.phoneme_type(s);
        let start_tick = phrase[0][0].position;
        let last_group = &phrase[phrase.len() - 1];
        let end_tick = last_group[last_group.len() - 1].position + last_group[last_group.len() - 1].duration;

        let bar_ms_start = bar_length_ms(axis, start_tick);
        let bar_ticks_start = axis.ms_pos_to_tick_pos(bar_ms_start as f64);
        let sig_end = axis.time_signature_at_tick(end_tick);
        let bpm_end = axis.get_bpm_at_tick(end_tick);
        let bar_ms_end = bar_length_ms(axis, end_tick);
        let bar_ticks_end = axis.ms_pos_to_tick_pos(bar_ms_end as f64);
        let sentence_dur_ms = bar_ms_start + axis.ms_between_tick_pos(start_tick as f64, end_tick as f64) as i32 + bar_ms_end;
        let sentence_dur_ticks = bar_ticks_start + (end_tick - start_tick) + bar_ticks_end;

        let mut note_ph_index = vec![1];
        let mut align_points = Vec::new();

        let pad_tick = start_tick - bar_ticks_start;
        let (bar_start, beat_start, _) = axis.tick_pos_to_bar_beat(pad_tick);
        let sig_pad = axis.time_signature_at_tick(pad_tick);
        let pad_start = HtsNote::new(
            vec!["pau".into()],
            sig_pad.beat_per_bar,
            sig_pad.beat_unit,
            bar_start,
            beat_start,
            base.key,
            axis.get_bpm_at_tick(pad_tick),
            0,
            false,
            true,
            "",
            "",
            0.0,
            bar_ms_start as f64,
            pad_tick,
            bar_ticks_start,
        );
        let mut phonemes = note_to_phonemes(0, &pad_start.symbols, kind_of);
        hooks.phoneme_context(&mut phonemes, &phrase[0], base)?;
        let mut notes = vec![pad_start];

        for group in phrase {
            for mut note in base.make_syllables(hooks, group, start_tick, axis)? {
                note.start_ms += bar_ms_start as f64;
                note.end_ms += bar_ms_start as f64;
                let mut note_phonemes = note_to_phonemes(notes.len(), &note.symbols, kind_of);
                hooks.phoneme_context(&mut note_phonemes, group, base)?;
                let mut first_vowel = 0;
                for (i, symbol) in note.symbols.iter().enumerate() {
                    if base.is_vowel(symbol)? {
                        first_vowel = i;
                        break;
                    }
                }
                align_points.push(((phonemes.len() + first_vowel) as i32, axis.tick_pos_to_ms_pos(note.position_ticks as f64) + bar_ms_start as f64));
                phonemes.extend(note_phonemes);
                notes.push(note);
            }
            note_ph_index.push(phonemes.len() as i32);
        }

        let (bar_end, beat_end, _) = axis.tick_pos_to_bar_beat(end_tick);
        let pad_end = HtsNote::new(
            vec!["pau".into()],
            sig_end.beat_per_bar,
            sig_end.beat_unit,
            bar_end,
            beat_end,
            base.key,
            bpm_end,
            0,
            false,
            true,
            "",
            "",
            (sentence_dur_ms - bar_ms_end) as f64,
            sentence_dur_ms as f64,
            end_tick,
            bar_ticks_end,
        );
        let mut end_phonemes = note_to_phonemes(notes.len(), &pad_end.symbols, kind_of);
        hooks.phoneme_context(&mut end_phonemes, last_group, base)?;
        phonemes.extend(end_phonemes);
        align_points.push((phonemes.len() as i32, axis.tick_pos_to_ms_pos((pad_end.position_ticks + pad_end.duration_ticks) as f64) + bar_ms_start as f64));
        notes.push(pad_end);

        let mut sentence = HtsSentence::new(notes, phonemes);
        sentence.update_resolution(base.resolution);
        sentence.phrase.total_notes = sentence.notes.len() as i32 - 2;
        sentence.phrase.total_phonemes = sentence.phonemes.len() as i32 - 3;
        sentence.phrase.total_phrases = 1;
        let count = sentence.notes.len() as i32;
        for (i, note) in sentence.notes.iter_mut().enumerate() {
            note.index = i as i32;
            note.index_backwards = count - i as i32 - 1;
            note.sentence_dur_ms = sentence_dur_ms as f64;
            note.sentence_dur_ticks = sentence_dur_ticks;
        }
        sentence.link_notes();
        Ok((sentence, note_ph_index, align_points, bar_ms_start))
    }

    /// `Process`: the timing of the note at `position`, positions in ticks from it.
    pub fn result(&self, position: i32) -> anyhow::Result<&[(String, i32)]> {
        self.part_result.get(&position).map(Vec::as_slice).ok_or_else(|| anyhow::anyhow!("Part result not found"))
    }

    #[cfg(test)]
    pub(crate) fn insert_result(&mut self, position: i32, result: Vec<(String, i32)>) {
        self.part_result.insert(position, result);
    }
}

#[cfg(test)]
mod tests {
    use openutau_core::ustx::{UTempo, UTimeSignature};

    use super::*;

    struct Plain;

    impl HtsPhonemizerHooks for Plain {
        fn note_context(&self, _note: &mut HtsNote, _score_note: &ScoreNote, _base: &HtsPhonemizerBase) -> anyhow::Result<()> {
            Ok(())
        }

        fn phoneme_context(&self, phonemes: &mut [HtsPhoneme], _notes: &[ScoreNote], _base: &HtsPhonemizerBase) -> anyhow::Result<()> {
            phonemes.iter_mut().for_each(|p| p.flag1 = "00".into());
            Ok(())
        }

        fn send_score(&self, _phrase: &[Vec<ScoreNote>], _paths: &HtsPaths, _ctx: &PhonemizerContext) -> anyhow::Result<()> {
            Ok(())
        }
    }

    fn axis() -> TimeAxis {
        let mut axis = TimeAxis::default();
        axis.build_segments(480, &[UTimeSignature::new(0, 4, 4)], &[UTempo::new(0, 120.0)]);
        axis
    }

    fn phonemizer() -> HtsLabelPhonemizer {
        let mut phonemizer = HtsLabelPhonemizer::default();
        let dictionary = &mut phonemizer.base.dictionary;
        dictionary.load_conf("VOWELS=\"a,i,u,e,o,N\"\nPHONEME_CL=\"cl\"\nVOWEL_REDUCTION=\"'\"\nMACRON=\"ー\"\n");
        dictionary.load_table("か k a\nあ a\nかい k a i\n");
        phonemizer.base.g2p = Some(dictionary.build_g2p().unwrap());
        phonemizer.base.lang = "JPN".into();
        phonemizer
    }

    fn note(lyric: &str, position: i32, duration: i32) -> ScoreNote {
        ScoreNote { lyric: Some(lyric.into()), tone: 60, position, duration, ..Default::default() }
    }

    #[test]
    fn sentence_is_padded_and_aligned_at_the_vowels() {
        let phonemizer = phonemizer();
        let phrase = vec![vec![note("か", 1920, 480)], vec![note("あ", 2400, 480)]];

        let (sentence, note_ph_index, align_points, bar_ms) = phonemizer.build_sentence(&Plain, &phrase, &axis()).unwrap();

        let symbols: Vec<&str> = sentence.phonemes.iter().map(|p| p.symbol.as_str()).collect();
        assert_eq!(symbols, vec!["pau", "k", "a", "a", "pau"]);
        assert_eq!(note_ph_index, vec![1, 3, 4]);
        assert_eq!(align_points, vec![(2, 4000.0), (3, 4500.0), (5, 7000.0)]);
        assert_eq!(bar_ms, 2000);
        let times: Vec<(f64, f64)> = sentence.notes.iter().map(|n| (n.start_ms, n.end_ms)).collect();
        // C# truncates the ms between ticks, 499.99... at 120 BPM.
        assert_eq!(times, vec![(0.0, 2000.0), (2000.0, 2499.0), (2499.0, 2999.0), (2999.0, 4999.0)]);
        assert_eq!((sentence.phrase.total_notes, sentence.phrase.total_phonemes), (2, 2));
        let line = sentence.dump(1);
        assert!(line.starts_with("20000000 24990000 c@xx^pau-k+a=a_xx%00^00_00~00-1!2[xx$1]xx/A:xx-xx-xx@xx~xx/B:2_1_1@JPN|xx/"), "{line}");
    }

    #[test]
    fn extension_notes_take_the_next_syllables() {
        let phonemizer = phonemizer();
        let phrase = vec![vec![note("かい", 1920, 480), note("+", 2400, 240)]];

        let (sentence, note_ph_index, _, _) = phonemizer.build_sentence(&Plain, &phrase, &axis()).unwrap();

        let notes: Vec<(Vec<String>, i32, i32)> = sentence.notes[1..3].iter().map(|n| (n.symbols.clone(), n.position_ticks, n.duration_ticks)).collect();
        assert_eq!(notes, vec![(vec!["k".to_string(), "a".into()], 1920, 480), (vec!["i".to_string()], 2400, 240)]);
        assert_eq!(note_ph_index, vec![1, 4]);
    }

    #[test]
    fn excess_notes_merge_and_missing_notes_fail_like_csharp() {
        let phonemizer = phonemizer();
        let merged = vec![vec![note("か", 1920, 480), note("+", 2400, 240)]];
        let split = vec![vec![note("かい", 1920, 480)]];

        let (sentence, _, _, _) = phonemizer.build_sentence(&Plain, &merged, &axis()).unwrap();

        assert_eq!(sentence.notes[1].duration_ticks, 720);
        assert_eq!(phonemizer.build_sentence(&Plain, &split, &axis()).unwrap_err().to_string(), "Object reference not set to an instance of an object.");
    }

    #[test]
    fn unknown_lyrics_become_their_valid_symbols_or_pau() {
        let phonemizer = phonemizer();

        assert_eq!(phonemizer.base.symbols(&note("k a", 0, 1)).unwrap(), vec!["k", "a"]);
        assert_eq!(phonemizer.base.symbols(&note("xyz", 0, 1)).unwrap(), vec!["pau"]);
        assert_eq!(phonemizer.base.symbols(&ScoreNote { phonetic_hint: Some("a q".into()), ..note("か", 0, 1) }).unwrap(), vec!["a"]);
    }

    #[test]
    fn hash_covers_lyrics_hints_and_tone_shift() {
        let plain = vec![vec![note("か", 0, 480)]];
        let hinted = vec![vec![ScoreNote { phonetic_hint: Some("k a".into()), ..note("か", 0, 480) }]];

        let a = hash_phrase_groups(&plain, 0).unwrap();
        assert_ne!(a, hash_phrase_groups(&hinted, 0).unwrap());
        assert_ne!(a, hash_phrase_groups(&plain, 1).unwrap());
    }

    #[test]
    fn results_are_found_by_note_position() {
        let mut phonemizer = phonemizer();
        phonemizer.insert_result(480, vec![("a".into(), 0)]);

        assert_eq!(phonemizer.result(480).unwrap(), &[("a".to_string(), 0)]);
        assert_eq!(phonemizer.result(0).unwrap_err().to_string(), "Part result not found");
    }
}
