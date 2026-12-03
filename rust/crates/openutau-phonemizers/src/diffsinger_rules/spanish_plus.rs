//! `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerSpanishPlusPhonemizer.cs`: "'" makes a glottal
//! onset, and b, d, g soften to B, D, G after a sound other than m, n, l or a pause.

use anyhow::bail;
use openutau_core::api::{Note, Phoneme, PhonemizerResult};

use crate::base::machine_learning::PartResults;

pub const DICTIONARY: &str = "dsdict-es.yaml";
pub const LANG_CODE: &str = "es";
pub const VOWELS: &[&str] = &["a", "e", "i", "o", "u"];
pub const CONSONANTS: &[&str] = &[
    "b", "B", "ch", "d", "D", "f", "g", "G", "gn", "I", "k", "l", "ll", "m", "n", "p", "r", "rr", "s", "t", "U", "w", "x",
    "y", "Y", "z",
];

/// Lead of a glottal stop before a vowel that has no consonants to replace.
const GLOTTAL_PRE_ROLL: i32 = 120;

/// `GetPreviousPhoneme`: the last phoneme of the nearest earlier note that has phonemes.
fn previous_phoneme(results: &PartResults, position: i32) -> String {
    results
        .phonemes
        .iter()
        .filter(|(key, phonemes)| **key < position && !phonemes.is_empty())
        .max_by_key(|(key, _)| **key)
        .and_then(|(_, phonemes)| phonemes.last())
        .map(|(symbol, _)| symbol.clone())
        .unwrap_or_default()
}

const SOFTENED: [(&str, &str); 3] = [("g", "G"), ("d", "D"), ("b", "B")];

fn should_soften(phoneme: &str, prev_phoneme: &str, lang: &str) -> bool {
    let clean_prev = prev_phoneme.replace(lang, "");
    if matches!(clean_prev.as_str(), "" | "SP" | "AP" | "m" | "n" | "l") {
        return false;
    }
    SOFTENED.iter().any(|(plain, _)| phoneme == *plain || phoneme == format!("{lang}{plain}"))
}

fn soften(phoneme: &str, lang: &str, has_phoneme: &impl Fn(&str) -> bool) -> String {
    for (plain, soft) in SOFTENED {
        if phoneme == plain || phoneme == format!("{lang}{plain}") {
            let prefixed = format!("{lang}{soft}");
            return if has_phoneme(&prefixed) { prefixed } else { soft.to_string() };
        }
    }
    phoneme.to_string()
}

/// `ResolveGlottalPhoneme`: vf at a phrase start, else cl, else q; None without any.
fn glottal(prev_neighbour: Option<&Note>, lang: &str, has_phoneme: &impl Fn(&str) -> bool) -> Option<String> {
    if has_phoneme("vf") && prev_neighbour.is_none_or(|n| n.lyric.trim().is_empty()) {
        return Some("vf".into());
    }
    if has_phoneme("cl") {
        return Some("cl".into());
    }
    let prefixed_q = format!("{lang}q");
    if has_phoneme(&prefixed_q) {
        return Some(prefixed_q);
    }
    has_phoneme("q").then(|| "q".into())
}

/// `Process`, over the part results of the timing model. `has_phoneme` is `HasPhoneme`.
pub fn process(
    notes: &[Note],
    prev_neighbour: Option<&Note>,
    results: &PartResults,
    has_phoneme: impl Fn(&str) -> bool,
) -> anyhow::Result<PhonemizerResult> {
    match notes[0].lyric.as_str() {
        "-" => return Ok(PhonemizerResult::simple("SP")),
        "br" => return Ok(PhonemizerResult::simple("AP")),
        _ => {}
    }
    let Some(phonemes) = results.phonemes.get(&notes[0].position) else {
        bail!("Result not found in the part");
    };
    let lang = format!("{LANG_CODE}/");
    let mut processed = Vec::with_capacity(phonemes.len() + 1);

    // The G2p reads "'" as consonants; a glottal stop takes their place.
    let mut start_index = 0;
    if notes[0].lyric.starts_with('\'') {
        while start_index < phonemes.len() && !VOWELS.contains(&phonemes[start_index].0.replace(&lang, "").as_str()) {
            start_index += 1;
        }
        if let Some(glottal) = glottal(prev_neighbour, &lang, &has_phoneme) {
            if start_index < phonemes.len() {
                let position = if start_index > 0 { phonemes[0].1 } else { phonemes[start_index].1 - GLOTTAL_PRE_ROLL };
                processed.push(Phoneme::new(glottal, position));
            }
        }
    }

    let mut prev_phoneme = if prev_neighbour.is_some() && !notes[0].lyric.starts_with('+') {
        previous_phoneme(results, notes[0].position)
    } else {
        String::new()
    };
    for (symbol, position) in &phonemes[start_index..] {
        let phoneme = if should_soften(symbol, &prev_phoneme, &lang) { soften(symbol, &lang, &has_phoneme) } else { symbol.clone() };
        processed.push(Phoneme::new(phoneme.clone(), *position));
        prev_phoneme = phoneme;
    }
    Ok(PhonemizerResult { phonemes: processed })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(lyric: &str, position: i32) -> Note {
        Note { lyric: lyric.into(), position, duration: 480, tone: 60, ..Default::default() }
    }

    fn results(entries: &[(i32, &[(&str, i32)])]) -> PartResults {
        let mut results = PartResults::default();
        for (position, phonemes) in entries {
            results.phonemes.insert(*position, owned(phonemes));
        }
        results
    }

    fn owned(items: &[(&str, i32)]) -> Vec<(String, i32)> {
        items.iter().map(|(s, t)| (s.to_string(), *t)).collect()
    }

    fn run(lyric: &str, position: i32, prev: Option<&Note>, results: &PartResults, symbols: &[&str]) -> Vec<(String, i32)> {
        let result = process(&[note(lyric, position)], prev, results, |p| symbols.contains(&p)).unwrap();
        result.phonemes.into_iter().map(|p| (p.phoneme, p.position)).collect()
    }

    #[test]
    fn dash_and_br_are_pauses_and_a_missing_result_fails() {
        let empty = PartResults::default();

        assert_eq!(run("-", 0, None, &empty, &[]), owned(&[("SP", 0)]));
        assert_eq!(run("br", 0, None, &empty, &[]), owned(&[("AP", 0)]));
        let error = process(&[note("gato", 0)], None, &empty, |_| false).unwrap_err();
        assert_eq!(error.to_string(), "Result not found in the part");
    }

    #[test]
    fn voiced_stops_soften_after_a_vowel_but_not_after_a_nasal_or_at_a_phrase_start() {
        let results = results(&[
            (0, &[("es/a", 0)]),
            (480, &[("es/g", -60), ("es/a", 0), ("d", 200), ("o", 300)]),
            (960, &[("n", -40)]),
            (1440, &[("b", -50), ("a", 0)]),
        ]);
        let prev = note("a", 0);
        let symbols = ["es/G", "D"];

        assert_eq!(run("lago", 480, Some(&prev), &results, &symbols), owned(&[("es/G", -60), ("es/a", 0), ("D", 200), ("o", 300)]));
        assert_eq!(run("ba", 1440, Some(&prev), &results, &symbols), owned(&[("b", -50), ("a", 0)]));
        assert_eq!(run("lago", 480, None, &results, &symbols), owned(&[("es/g", -60), ("es/a", 0), ("D", 200), ("o", 300)]));
        assert_eq!(run("+", 480, Some(&prev), &results, &symbols), owned(&[("es/g", -60), ("es/a", 0), ("D", 200), ("o", 300)]));
    }

    #[test]
    fn an_apostrophe_replaces_the_consonants_before_the_vowel_with_a_glottal_stop() {
        let results = results(&[(0, &[("es/d", -80), ("es/a", 0)]), (480, &[("es/o", 0)])]);
        let prev = note("a", -480);

        assert_eq!(run("'a", 0, Some(&prev), &results, &["cl"]), owned(&[("cl", -80), ("es/a", 0)]));
        assert_eq!(run("'o", 480, Some(&prev), &results, &["cl"]), owned(&[("cl", -120), ("es/o", 0)]));
        assert_eq!(run("'o", 480, Some(&prev), &results, &["es/q", "q"]), owned(&[("es/q", -120), ("es/o", 0)]));
        assert_eq!(run("'o", 480, Some(&prev), &results, &["q"]), owned(&[("q", -120), ("es/o", 0)]));
    }

    #[test]
    fn vocal_fry_opens_a_phrase_and_without_a_glottal_symbol_the_stop_is_dropped() {
        let results = results(&[(0, &[("es/d", -80), ("es/a", 0)])]);
        let blank = note(" ", -480);

        assert_eq!(run("'a", 0, None, &results, &["vf", "cl"]), owned(&[("vf", -80), ("es/a", 0)]));
        assert_eq!(run("'a", 0, Some(&blank), &results, &["vf", "cl"]), owned(&[("vf", -80), ("es/a", 0)]));
        assert_eq!(run("'a", 0, None, &results, &[]), owned(&[("es/a", 0)]));
    }

    #[test]
    fn an_apostrophe_without_a_vowel_keeps_nothing() {
        let results = results(&[(0, &[("es/d", -80), ("es/s", 0)])]);

        assert_eq!(run("'s", 0, None, &results, &["cl"]), owned(&[]));
    }
}
