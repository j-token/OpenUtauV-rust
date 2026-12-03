//! `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerBrapaPhonemizer.cs` (class
//! `DiffSingerRefTestPhonemizer`): Brazilian Portuguese rules on top of the refined phonemizer.
//! Final s9 and r9 link to the next word, cl after a nasal vowel becomes ng before a voiced
//! plosive, and very short a, i, u reduce.

use openutau_core::api::Note;

use super::refined::{DsPhoneme, PhonemesPerNote, RefinedReplacements};

pub const CLASS_NAME: &str = "DiffSingerRefTestPhonemizer";
pub const DICTIONARY: &str = "dsdict-brapa.yaml";
pub const LANG_CODE: &str = "pt";
pub const VOWELS: &[&str] = &["a", "ae", "ah", "an", "ax", "e", "eh", "en", "i", "i0", "in", "o", "oh", "on", "u", "u0", "un"];
pub const CONSONANTS: &[&str] = &[
    "b", "ch", "d", "dj", "f", "g", "h", "h9", "hr", "j", "k", "l", "lh", "m", "n", "ng", "nh", "p", "r", "r9", "rh", "rr",
    "rw", "s", "s9", "sh", "t", "v", "w", "wn", "x", "y", "yn", "z", "z9", "cl", "vf",
];
const NASAL_VOWELS: &[&str] = &["an", "en", "in", "on", "un"];
const VOICED_CONSONANTS: &[&str] = &["b", "d", "g", "d", "dj", "j", "l", "lh", "m", "n", "ng", "nh", "v", "z"];
const VOICED_PLOSIVES: &[&str] = &["b", "d", "g", "dj"];

/// Reductions of phonemes this short, in ms.
const SHORT_MS: f64 = 45.0;

const LANG: &str = "pt/";

fn without_lang(phoneme: &str) -> &str {
    phoneme.strip_prefix(LANG).unwrap_or(phoneme)
}

fn is_in(list: &[&str], phoneme: &str) -> bool {
    !phoneme.is_empty() && list.contains(&without_lang(phoneme))
}

fn is_as_typed(note: &Note) -> bool {
    note.phonetic_hint.as_deref().is_some_and(|hint| !hint.is_empty()) || note.lyric.starts_with('/')
}

fn first_phoneme(word: &[PhonemesPerNote]) -> Option<&DsPhoneme> {
    word.iter().flat_map(|note| &note.phonemes).find(|p| !p.symbol.is_empty())
}

/// `ApplyWordBoundaryRulesToPhoneme`.
fn link_to_next_word(
    phoneme: &DsPhoneme,
    word: &[PhonemesPerNote],
    next_word: &[PhonemesPerNote],
    note_phonemes: &[DsPhoneme],
    index: usize,
    replacements: &RefinedReplacements,
) -> DsPhoneme {
    if phoneme.symbol.is_empty() {
        return phoneme.clone();
    }
    let uses_lang = word.iter().flat_map(|note| &note.phonemes).any(|p| p.symbol.starts_with(LANG));
    let prefix = if uses_lang { LANG } else { "" };
    let Some(next) = first_phoneme(next_word) else {
        return phoneme.clone();
    };
    let symbol = phoneme.symbol.as_str();
    let s9 = replacements.replacement("s9");
    let r9 = replacements.replacement("r9");
    let linked = if symbol == s9 && is_in(VOWELS, &next.symbol) {
        Some(format!("{prefix}z"))
    } else if symbol == s9 && is_in(VOICED_CONSONANTS, &next.symbol) {
        Some(replacements.replacement("z9"))
    } else if symbol == r9 && is_in(VOWELS, &next.symbol) {
        Some(format!("{prefix}r"))
    } else if (symbol == "cl" || symbol == "pt/cl")
        && index > 0
        && is_in(NASAL_VOWELS, &note_phonemes[index - 1].symbol)
        && is_in(VOICED_PLOSIVES, &next.symbol)
    {
        Some(format!("{prefix}ng"))
    } else {
        None
    };
    match linked {
        Some(symbol) => DsPhoneme::new(symbol, phoneme.speaker.clone()),
        None => phoneme.clone(),
    }
}

/// `EditPhonemesForWord`: the last phoneme of the word may change to link with the next word,
/// whose phonemes are as `ProcessWord` made them.
pub fn edit_phonemes_for_word(
    word: &[PhonemesPerNote],
    word_notes: &[Note],
    next_word: Option<&[PhonemesPerNote]>,
    replacements: &RefinedReplacements,
) -> Vec<PhonemesPerNote> {
    let as_typed = is_as_typed(&word_notes[0]);
    word.iter()
        .enumerate()
        .map(|(note_index, note)| {
            if as_typed {
                return note.clone();
            }
            let is_last_note = note_index == word.len() - 1;
            let phonemes = note
                .phonemes
                .iter()
                .enumerate()
                .map(|(index, phoneme)| match next_word {
                    Some(next_word) if is_last_note && index == note.phonemes.len() - 1 && !next_word.is_empty() => {
                        link_to_next_word(phoneme, word, next_word, &note.phonemes, index, replacements)
                    }
                    _ => phoneme.clone(),
                })
                .collect();
            PhonemesPerNote { position: note.position, tone: note.tone, phonemes }
        })
        .collect()
}

/// `ApplyDurationBasedReplacements`: a, i and u no longer than 45 ms become ax, i0 and u0.
/// `is_valid_phoneme` is `IsValidPhoneme`: in the dictionary and in the model's phoneme list.
pub fn apply_duration_based_replacements(
    phoneme: &str,
    duration_ms: f64,
    note: &Note,
    replacements: &RefinedReplacements,
    is_valid_phoneme: impl Fn(&str) -> bool,
) -> String {
    if phoneme.is_empty() || is_as_typed(note) || !(duration_ms > 0.0 && duration_ms <= SHORT_MS) {
        return phoneme.to_string();
    }
    let prefix = if phoneme.starts_with(LANG) { LANG } else { "" };
    for (full, reduced) in [("a", "ax"), ("i", "i0"), ("u", "u0")] {
        if phoneme == format!("{prefix}{full}") {
            let prefixed = format!("{prefix}{reduced}");
            return if is_valid_phoneme(&prefixed) { prefixed } else { replacements.replacement(reduced) };
        }
    }
    phoneme.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(groups: &[(i32, &[&str])]) -> Vec<PhonemesPerNote> {
        groups
            .iter()
            .map(|(position, symbols)| PhonemesPerNote {
                position: *position,
                tone: 60,
                phonemes: symbols.iter().map(|s| DsPhoneme::new(*s, "")).collect(),
            })
            .collect()
    }

    fn symbols(word: &[PhonemesPerNote]) -> Vec<Vec<String>> {
        word.iter().map(|n| n.phonemes.iter().map(|p| p.symbol.clone()).collect()).collect()
    }

    fn note(lyric: &str) -> Note {
        Note { lyric: lyric.into(), ..Default::default() }
    }

    fn edit(current: &[(i32, &[&str])], next: Option<&[(i32, &[&str])]>, replacements: &RefinedReplacements) -> Vec<Vec<String>> {
        let next = next.map(word);
        symbols(&edit_phonemes_for_word(&word(current), &[note("x")], next.as_deref(), replacements))
    }

    #[test]
    fn final_s9_links_as_z_before_a_vowel_and_z9_before_a_voiced_consonant() {
        let none = RefinedReplacements::default();
        let mais = [(-1, &["m"][..]), (0, &["a", "y", "s9"][..])];

        assert_eq!(edit(&mais, Some(&[(-1, &[]), (480, &["a"])]), &none), [vec!["m"], vec!["a", "y", "z"]]);
        assert_eq!(edit(&mais, Some(&[(-1, &["d"]), (480, &["e"])]), &none), [vec!["m"], vec!["a", "y", "z9"]]);
        assert_eq!(edit(&mais, Some(&[(-1, &["t"]), (480, &["e"])]), &none), [vec!["m"], vec!["a", "y", "s9"]]);
        assert_eq!(edit(&mais, None, &none), [vec!["m"], vec!["a", "y", "s9"]]);
    }

    #[test]
    fn final_r9_links_as_r_before_a_vowel() {
        let none = RefinedReplacements::default();

        assert_eq!(edit(&[(-1, &["f"]), (0, &["a", "r9"])], Some(&[(-1, &[]), (480, &["i"])]), &none), [vec!["f"], vec!["a", "r"]]);
        assert_eq!(edit(&[(-1, &["f"]), (0, &["a", "r9"])], Some(&[(-1, &["b"]), (480, &["i"])]), &none), [vec!["f"], vec!["a", "r9"]]);
    }

    #[test]
    fn cl_after_a_nasal_vowel_becomes_ng_before_a_voiced_plosive() {
        let none = RefinedReplacements::default();

        assert_eq!(edit(&[(-1, &["s"]), (0, &["an", "cl"])], Some(&[(-1, &["b"]), (480, &["o"])]), &none), [vec!["s"], vec!["an", "ng"]]);
        assert_eq!(edit(&[(-1, &["s"]), (0, &["a", "cl"])], Some(&[(-1, &["b"]), (480, &["o"])]), &none), [vec!["s"], vec!["a", "cl"]]);
    }

    #[test]
    fn prefixed_words_link_with_prefixed_replacements() {
        let mut replacements = RefinedReplacements::default();
        replacements.add_language_prefix(LANG_CODE, VOWELS.iter().chain(CONSONANTS).copied());

        let linked = edit(&[(-1, &["pt/m"]), (0, &["pt/a", "pt/s9"])], Some(&[(-1, &["pt/d"]), (480, &["pt/e"])]), &replacements);
        let vowel = edit(&[(-1, &["pt/m"]), (0, &["pt/a", "pt/s9"])], Some(&[(-1, &[]), (480, &["pt/a"])]), &replacements);

        assert_eq!(linked, [vec!["pt/m"], vec!["pt/a", "pt/z9"]]);
        assert_eq!(vowel, [vec!["pt/m"], vec!["pt/a", "pt/z"]]);
    }

    #[test]
    fn a_phonetic_hint_or_slash_lyric_is_kept() {
        let none = RefinedReplacements::default();
        let current = word(&[(-1, &["m"]), (0, &["a", "s9"])]);
        let next = word(&[(-1, &[]), (480, &["a"])]);
        let hinted = Note { lyric: "mas".into(), phonetic_hint: Some("m a s9".into()), ..Default::default() };

        let edited = edit_phonemes_for_word(&current, &[hinted], Some(&next), &none);
        let slashed = edit_phonemes_for_word(&current, &[note("/mas")], Some(&next), &none);

        assert_eq!(edited, current);
        assert_eq!(slashed, current);
    }

    #[test]
    fn short_a_i_u_reduce() {
        let none = RefinedReplacements::default();
        let mut prefixed = RefinedReplacements::default();
        prefixed.add_language_prefix(LANG_CODE, VOWELS.iter().copied());
        let all_valid = |_: &str| true;
        let none_valid = |_: &str| false;
        let n = note("casa");

        assert_eq!(apply_duration_based_replacements("a", 30.0, &n, &none, all_valid), "ax");
        assert_eq!(apply_duration_based_replacements("pt/i", 45.0, &n, &none, all_valid), "pt/i0");
        assert_eq!(apply_duration_based_replacements("u", 20.0, &n, &prefixed, none_valid), "pt/u0");
        assert_eq!(apply_duration_based_replacements("a", 46.0, &n, &none, all_valid), "a");
        assert_eq!(apply_duration_based_replacements("e", 20.0, &n, &none, all_valid), "e");
        assert_eq!(apply_duration_based_replacements("a", 0.0, &n, &none, all_valid), "a");
        assert_eq!(apply_duration_based_replacements("a", 20.0, &note("/casa"), &none, all_valid), "a");
    }
}
