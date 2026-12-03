//! The phoneme rules of `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerRefinedPhonemizer.cs`
//! that need no model: the `replacements` of its dictionary, which also merge and split phonemes,
//! and the timing of `EditTimedPhonemes`.

use indexmap::IndexMap;
use openutau_core::api::Note;
use serde_yaml::Value;

use crate::yaml_util::scalar;

/// `dsRefPhoneme`.
#[derive(Clone, Debug, PartialEq)]
pub struct DsPhoneme {
    pub symbol: String,
    pub speaker: String,
}

impl DsPhoneme {
    pub fn new(symbol: impl Into<String>, speaker: impl Into<String>) -> Self {
        DsPhoneme { symbol: symbol.into(), speaker: speaker.into() }
    }
}

/// `phPerNote`: the phonemes from a note's position up to the next note; position -1 holds the
/// consonants before the first note.
#[derive(Clone, Debug, PartialEq)]
pub struct PhonemesPerNote {
    pub position: i32,
    pub tone: i32,
    pub phonemes: Vec<DsPhoneme>,
}

/// A `from` or `to` of a replacement: one symbol or a list.
fn symbols(value: Option<&Value>) -> Option<Vec<String>> {
    match value? {
        Value::Sequence(items) => Some(items.iter().filter_map(scalar).collect()),
        Value::Tagged(tagged) => symbols(Some(&tagged.value)),
        other => scalar(other).map(|s| vec![s]),
    }
}

/// `DiffSingerRefG2pDictionaryData.replacements`, split by shape. Keys and values of several
/// symbols are joined with "|". Rules keep the dictionary order, which decides between overlapping
/// rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefinedReplacements {
    /// One symbol to one symbol; the G2p remapper uses these.
    pub single: IndexMap<String, String>,
    pub merge: IndexMap<String, String>,
    pub split: IndexMap<String, String>,
    pub many_to_many: IndexMap<String, String>,
}

impl RefinedReplacements {
    pub fn from_value(doc: &Value) -> Self {
        let mut replacements = RefinedReplacements::default();
        let Some(rules) = doc.get("replacements").and_then(Value::as_sequence) else {
            return replacements;
        };
        for rule in rules {
            let from_value = rule.get("from");
            let to_value = rule.get("to");
            let (Some(from), Some(to)) = (symbols(from_value), symbols(to_value)) else {
                continue;
            };
            let is_scalar = |v: Option<&Value>| v.is_some_and(|v| !matches!(v, Value::Sequence(_)));
            if is_scalar(from_value) && is_scalar(to_value) {
                replacements.single.insert(from[0].clone(), to[0].clone());
            }
            match (from.len(), to.len()) {
                (f, 1) if f > 1 => {
                    replacements.merge.insert(from.join("|"), to[0].clone());
                }
                (1, t) if t > 1 => {
                    replacements.split.insert(from[0].clone(), to.join("|"));
                }
                (f, t) if f > 1 && t > 1 => {
                    replacements.many_to_many.insert(from.join("|"), to.join("|"));
                }
                _ => {}
            }
        }
        replacements
    }

    /// `ConfigureLanguageSpecificReplacements`, for voicebanks with language ids: base G2p symbols
    /// without a replacement become `<code>/<symbol>`, and the symbols matched by merge, split and
    /// many-to-many rules get the prefix too.
    pub fn add_language_prefix<'a>(&mut self, code: &str, base_symbols: impl IntoIterator<Item = &'a str>) {
        for symbol in base_symbols {
            if !self.single.contains_key(symbol) {
                self.single.insert(symbol.to_string(), format!("{code}/{symbol}"));
            }
        }
        let prefix_all = |key: &str| key.split('|').map(|part| format!("{code}/{part}")).collect::<Vec<_>>().join("|");
        self.merge = self.merge.drain(..).map(|(from, to)| (prefix_all(&from), to)).collect();
        self.split = self.split.drain(..).map(|(from, to)| (format!("{code}/{from}"), to)).collect();
        self.many_to_many = self.many_to_many.drain(..).map(|(from, to)| (prefix_all(&from), to)).collect();
    }

    /// `GetReplacement`.
    pub fn replacement(&self, phoneme: &str) -> String {
        self.single.get(phoneme).cloned().unwrap_or_else(|| phoneme.to_string())
    }

    /// `ApplyPhonemeReplacements`: merge, then split, then many-to-many. Words with a phonetic
    /// hint on any note are kept as typed.
    pub fn apply(&self, phonemes: &[String], notes: &[Note]) -> Vec<String> {
        if notes.iter().any(|note| note.phonetic_hint.as_deref().is_some_and(|hint| !hint.is_empty())) {
            return phonemes.to_vec();
        }
        let merged = replace_runs(phonemes, &self.merge);
        let split: Vec<String> = merged
            .into_iter()
            .flat_map(|phoneme| match self.split.get(&phoneme) {
                Some(parts) => parts.split('|').map(String::from).collect(),
                None => vec![phoneme],
            })
            .collect();
        replace_runs(&split, &self.many_to_many)
    }
}

/// Replaces runs of phonemes that match a rule's "|"-joined key, trying the rules in order at each
/// position.
fn replace_runs(phonemes: &[String], rules: &IndexMap<String, String>) -> Vec<String> {
    if rules.is_empty() {
        return phonemes.to_vec();
    }
    let mut result = Vec::with_capacity(phonemes.len());
    let mut index = 0;
    'outer: while index < phonemes.len() {
        for (from, to) in rules {
            let pattern: Vec<&str> = from.split('|').collect();
            let end = index + pattern.len();
            if end <= phonemes.len() && phonemes[index..end].iter().zip(&pattern).all(|(p, q)| p == q) {
                result.extend(to.split('|').map(String::from));
                index = end;
                continue 'outer;
            }
        }
        result.push(phonemes[index].clone());
        index += 1;
    }
    result
}

/// `EditTimedPhonemes`: offers each phoneme with its length in ms to `replace`. Phoneme positions
/// are ticks relative to the note, and C# reads them as absolute ticks through `tick_to_ms`; the
/// last phoneme ends at the note length, plus the next word's first phoneme offset when known.
/// Phonemes without a positive length are kept.
pub fn edit_timed_phonemes(
    phonemes: Vec<(String, i32)>,
    note_dur_ms: i32,
    next_first_phoneme_dur_ms: Option<i32>,
    tick_to_ms: impl Fn(f64) -> f64,
    mut replace: impl FnMut(&str, f64) -> String,
) -> Vec<(String, i32)> {
    if note_dur_ms <= 0 {
        return phonemes;
    }
    let last_end = (note_dur_ms + next_first_phoneme_dur_ms.unwrap_or(0)) as f64;
    let starts: Vec<f64> = phonemes.iter().map(|(_, tick)| tick_to_ms(*tick as f64)).collect();
    phonemes
        .iter()
        .enumerate()
        .map(|(i, (symbol, tick))| {
            let end = starts.get(i + 1).copied().unwrap_or(last_end);
            let duration = end - starts[i];
            let symbol = if duration <= 0.0 { symbol.clone() } else { replace(symbol, duration) };
            (symbol, *tick)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn parse(yaml: &str) -> RefinedReplacements {
        RefinedReplacements::from_value(&serde_yaml::from_str(yaml).unwrap())
    }

    const YAML: &str = "replacements:\n- {from: a, to: ah}\n- {from: [t, s], to: ts}\n- {from: kw, to: [k, w]}\n- {from: [a, b, c], to: [x, y]}\n- {from: 1, to: one}\n";

    #[test]
    fn replacements_are_sorted_by_shape() {
        let replacements = parse(YAML);

        assert_eq!(replacements.single.get("a").map(String::as_str), Some("ah"));
        assert_eq!(replacements.single.get("1").map(String::as_str), Some("one"));
        assert_eq!(replacements.merge.get("t|s").map(String::as_str), Some("ts"));
        assert_eq!(replacements.split.get("kw").map(String::as_str), Some("k|w"));
        assert_eq!(replacements.many_to_many.get("a|b|c").map(String::as_str), Some("x|y"));
        assert_eq!(replacements.single.len(), 2);
        assert_eq!(parse("symbols: []"), RefinedReplacements::default());
    }

    #[test]
    fn merge_then_split_then_many_to_many() {
        let replacements = parse(YAML);
        let notes = [Note::default()];

        let result = replacements.apply(&strings(&["t", "s", "kw", "a", "a", "b", "c", "t"]), &notes);

        assert_eq!(result, ["ts", "k", "w", "a", "x", "y", "t"]);
    }

    #[test]
    fn a_phonetic_hint_on_any_note_skips_the_replacements() {
        let replacements = parse(YAML);
        let notes = [Note::default(), Note { phonetic_hint: Some("t s".into()), ..Default::default() }];

        assert_eq!(replacements.apply(&strings(&["t", "s"]), &notes), ["t", "s"]);
    }

    #[test]
    fn the_first_matching_rule_in_dictionary_order_wins() {
        let replacements = parse("replacements:\n- {from: [a, b], to: x}\n- {from: [a, b, c], to: y}\n");

        assert_eq!(replacements.apply(&strings(&["a", "b", "c"]), &[Note::default()]), ["x", "c"]);
    }

    #[test]
    fn language_prefixes_go_to_unreplaced_base_symbols_and_rule_sources() {
        let mut replacements = parse(YAML);

        replacements.add_language_prefix("pt", ["a", "e", "t"]);

        assert_eq!(replacements.replacement("a"), "ah");
        assert_eq!(replacements.replacement("e"), "pt/e");
        assert_eq!(replacements.replacement("zz"), "zz");
        assert_eq!(replacements.merge.get("pt/t|pt/s").map(String::as_str), Some("ts"));
        assert_eq!(replacements.split.get("pt/kw").map(String::as_str), Some("k|w"));
        assert_eq!(replacements.many_to_many.get("pt/a|pt/b|pt/c").map(String::as_str), Some("x|y"));
    }

    #[test]
    fn timed_phonemes_get_their_lengths_and_the_last_one_ends_at_the_note() {
        let phonemes = vec![("k".to_string(), -30), ("a".to_string(), 0), ("i".to_string(), 400)];
        let mut seen = Vec::new();

        let result = edit_timed_phonemes(phonemes.clone(), 500, None, |tick| tick, |symbol, ms| {
            seen.push((symbol.to_string(), ms));
            symbol.to_uppercase()
        });

        assert_eq!(seen, [("k".to_string(), 30.0), ("a".to_string(), 400.0), ("i".to_string(), 100.0)]);
        assert_eq!(result, [("K".to_string(), -30), ("A".to_string(), 0), ("I".to_string(), 400)]);
    }

    #[test]
    fn the_next_words_lead_shortens_the_last_phoneme_and_empty_lengths_are_kept() {
        let phonemes = vec![("a".to_string(), 0), ("n".to_string(), 450)];
        let mut seen = Vec::new();

        let result = edit_timed_phonemes(phonemes.clone(), 500, Some(-50), |tick| tick, |symbol, ms| {
            seen.push((symbol.to_string(), ms));
            symbol.to_string()
        });

        assert_eq!(seen, [("a".to_string(), 450.0)]);
        assert_eq!(result, phonemes);
        assert_eq!(edit_timed_phonemes(phonemes.clone(), 0, None, |t| t, |_, _| "x".into()), phonemes);
    }
}
