//! Maps note lyrics to Japanese vowels for the sine tone fallback (C# `Render/SineVowels.cs`).
//! The lyric-to-phonemes query (WanaKana normalization and the g2p-ja-mono dictionary) lives in
//! the phonemizer crate, which this crate cannot depend on; it is registered at startup.

use std::collections::HashMap;
use std::sync::Arc;

use once_cell::sync::Lazy;
use parking_lot::RwLock;

/// The monophone phonemes of a lyric, or `None` when the dictionary does not know it.
pub type PhonemeQuery = Arc<dyn Fn(&str) -> Option<Vec<String>> + Send + Sync>;

/// The vowel, and whether the lyric is that bare vowel.
type Analysis = (Option<char>, bool);

static QUERY: Lazy<RwLock<Option<PhonemeQuery>>> = Lazy::new(|| RwLock::new(None));
static CACHE: Lazy<RwLock<HashMap<String, Analysis>>> = Lazy::new(Default::default);

pub fn register_phoneme_query(query: PhonemeQuery) {
    *QUERY.write() = Some(query);
    CACHE.write().clear();
}

/// The vowel of a Japanese mora lyric and whether it is a bare vowel without a leading
/// consonant; `(None, false)` when the lyric is not a recognized Japanese mora.
pub fn analyze(lyric: &str) -> Analysis {
    let key = lyric.trim();
    if key.is_empty() {
        return (None, false);
    }
    if let Some(&cached) = CACHE.read().get(key) {
        return cached;
    }
    let Some(query) = QUERY.read().clone() else {
        return (None, false);
    };
    let result = match query(key) {
        Some(phonemes) if !phonemes.is_empty() => {
            let last = phonemes.last().unwrap();
            let mut chars = last.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if "aiueo".contains(c) => (Some(c), phonemes.len() == 1),
                _ => (None, false),
            }
        }
        _ => (None, false),
    };
    CACHE.write().insert(key.to_string(), result);
    result
}

pub fn get_vowel(lyric: &str) -> Option<char> {
    analyze(lyric).0
}

pub fn is_bare_vowel(lyric: &str) -> bool {
    analyze(lyric).1
}
