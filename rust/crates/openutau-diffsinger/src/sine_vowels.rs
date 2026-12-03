//! The lyric query of C# `Render/SineVowels.cs`, registered with the render crate, which cannot
//! reach the phonemizer crate's WanaKana and g2p-ja-mono dictionary itself.

use std::sync::Arc;

use openutau_phonemizers::g2p::japanese_monophone_g2p;
use openutau_phonemizers::wanakana;

pub fn register() {
    openutau_render::sine_vowels::register_phoneme_query(Arc::new(query_phonemes));
}

fn is_hiragana_char(c: char) -> bool {
    ('\u{3041}'..='\u{3096}').contains(&c) || c == 'ー'
}

fn is_katakana_char(c: char) -> bool {
    ('\u{30A1}'..='\u{30FC}').contains(&c)
}

fn is_romaji_char(c: char) -> bool {
    matches!(c as u32, 0x0000..=0x007F | 0x0100..=0x0101 | 0x0112..=0x0113 | 0x012A..=0x012B | 0x014C..=0x014D | 0x016A..=0x016B)
}

/// Hiragana for a plain kana sequence or a romaji mora that round-trips back to itself; `None`
/// for anything else, which rejects words of other languages like "hello", "day" or "la".
pub fn normalize_to_hiragana(lyric: &str) -> Option<String> {
    let lyric = lyric.trim().to_lowercase();
    let length = lyric.chars().count();
    if length == 0 || length > 4 {
        return None;
    }
    if lyric.chars().all(is_hiragana_char) || lyric.chars().all(is_katakana_char) {
        if !lyric.chars().all(|c| is_hiragana_char(c) || is_katakana_char(c)) {
            return None;
        }
        return (length <= 3).then(|| wanakana::to_hiragana(&lyric));
    }
    if !lyric.chars().all(is_romaji_char) {
        return None;
    }
    let hiragana = wanakana::to_hiragana(&lyric);
    (wanakana::to_romaji(&hiragana) == lyric).then_some(hiragana)
}

pub fn query_phonemes(lyric: &str) -> Option<Vec<String>> {
    let g2p = japanese_monophone_g2p();
    if let Some(phonemes) = normalize_to_hiragana(lyric).and_then(|hiragana| g2p.query(&hiragana)) {
        return Some(phonemes);
    }
    g2p.query(lyric)
}

#[cfg(test)]
mod tests {
    use openutau_render::sine_vowels::analyze;

    #[test]
    fn analyzes_lyrics_like_the_original() {
        super::register();
        let cases: &[(&str, Option<char>, bool)] = &[
            ("ka", Some('a'), false),
            ("ki", Some('i'), false),
            ("ku", Some('u'), false),
            ("ke", Some('e'), false),
            ("ko", Some('o'), false),
            ("shi", Some('i'), false),
            ("tsu", Some('u'), false),
            ("fu", Some('u'), false),
            ("sha", Some('a'), false),
            ("chi", Some('i'), false),
            ("jo", Some('o'), false),
            ("rya", Some('a'), false),
            ("si", Some('i'), false),
            ("tu", Some('u'), false),
            ("wo", Some('o'), true),
            ("か", Some('a'), false),
            ("し", Some('i'), false),
            ("つ", Some('u'), false),
            ("きゃ", Some('a'), false),
            ("カ", Some('a'), false),
            ("シ", Some('i'), false),
            ("ヌ", Some('u'), false),
            ("a", Some('a'), true),
            ("i", Some('i'), true),
            ("u", Some('u'), true),
            ("e", Some('e'), true),
            ("o", Some('o'), true),
            ("あ", Some('a'), true),
            ("い", Some('i'), true),
            ("", None, false),
            (" ", None, false),
            ("n", None, false),
            ("nn", None, false),
            ("ん", None, false),
            ("ン", None, false),
            ("hello", None, false),
            ("la", None, false),
            ("day", None, false),
            ("zzz", None, false),
            ("R", None, false),
            ("-", None, false),
        ];
        for &(lyric, vowel, bare) in cases {
            assert_eq!(analyze(lyric), (vowel, bare), "{lyric:?}");
        }
    }
}
