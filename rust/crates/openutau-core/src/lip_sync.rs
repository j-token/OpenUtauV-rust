//! `LipSync`: the mouth shape (viseme) a singer's portrait shows for the phoneme being sung.

use crate::ustx::UPhoneme;
use crate::util::time_axis::TimeAxis;

pub const VISEMES: [&str; 6] = ["a", "e", "i", "o", "u", "n"];
/// How far ahead of the play position the mouth moves, and how long a blend between shapes takes.
pub const BLEND_MS: i32 = 80;

const CLOSED: [&str; 10] = ["N", "M", "B", "P", "m", "b", "p", "mm", "bb", "pp"];
const NARROW: [&str; 6] = ["s", "sh", "ch", "ss", "y", "yy"];
const ROUND: [&str; 2] = ["w", "ww"];

/// `LeadTick`: the tick [`BLEND_MS`] after `abs_tick`.
pub fn lead_tick(time_axis: &TimeAxis, abs_tick: i32) -> i32 {
    time_axis.ms_pos_to_tick_pos(time_axis.tick_pos_to_ms_pos(abs_tick as f64) + BLEND_MS as f64)
}

/// `Base`: without a two-letter language prefix (`en/`, `ja_`) and trailing tone digits.
fn base(sym: &str) -> &str {
    let bytes = sym.as_bytes();
    let mut s = sym;
    if bytes.len() >= 3 && bytes[0].is_ascii_lowercase() && bytes[1].is_ascii_lowercase() && matches!(bytes[2], b'/' | b'_') {
        s = &s[3..];
    }
    s.trim_end_matches(|c: char| c.is_ascii_digit())
}

fn vowel(c: char) -> Option<&'static str> {
    match c {
        'a' => Some("a"),
        'e' => Some("e"),
        'i' => Some("i"),
        'o' => Some("o"),
        'u' => Some("u"),
        _ => None,
    }
}

/// `VisemeOf`.
pub fn viseme_of(sym: &str) -> Option<&'static str> {
    let b = base(sym);
    if b.is_empty() {
        return None;
    }
    if CLOSED.contains(&b) {
        return Some("n");
    }
    let l = b.to_lowercase();
    if matches!(l.as_str(), "sp" | "ap" | "cl" | "pau") {
        return Some("n");
    }
    if NARROW.contains(&l.as_str()) {
        return Some("i");
    }
    if ROUND.contains(&l.as_str()) {
        return Some("u");
    }
    l.chars().next().and_then(vowel)
}

/// `PlainVowelOf`: the vowel the symbol starts with.
pub fn plain_vowel_of(sym: &str) -> Option<&'static str> {
    base(sym).chars().next().and_then(|c| c.to_lowercase().next()).and_then(vowel)
}

/// `VisemeAt`: the shape for the phoneme under the part-relative `rel_tick`. A consonant without
/// its own shape takes the first vowel of its note's phonemes, else "a".
pub fn viseme_at(phonemes: &[UPhoneme], rel_tick: i32) -> Option<&'static str> {
    let cur = phonemes.iter().find(|ph| rel_tick >= ph.position && rel_tick < ph.end())?;
    if let Some(v) = viseme_of(&cur.phoneme) {
        return Some(v);
    }
    phonemes
        .iter()
        .filter(|p| p.parent == cur.parent)
        .find_map(|p| plain_vowel_of(&p.phoneme))
        .or(Some("a"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ustx::{UTempo, UTimeSignature};

    fn phoneme(phoneme: &str, position: i32, duration: i32, parent: Option<usize>) -> UPhoneme {
        UPhoneme { phoneme: phoneme.into(), position, duration, parent, ..UPhoneme::default() }
    }

    #[test]
    fn viseme_of_follows_the_original_table() {
        let cases = [
            ("a", Some("a")),
            ("ka", None),
            ("A", Some("a")),
            ("ja/o", Some("o")),
            ("en_eh1", Some("e")),
            ("zh/i3", Some("i")),
            ("Ja/a", None),
            ("N", Some("n")),
            ("n", None),
            ("mm", Some("n")),
            ("M", Some("n")),
            ("SP", Some("n")),
            ("Pau", Some("n")),
            ("cl", Some("n")),
            ("SH", Some("i")),
            ("yy", Some("i")),
            ("W", Some("u")),
            ("123", None),
            ("", None),
            ("uw", Some("u")),
        ];
        for (sym, expected) in cases {
            assert_eq!(viseme_of(sym), expected, "{sym}");
        }
    }

    #[test]
    fn plain_vowel_of_takes_the_first_letter() {
        assert_eq!(plain_vowel_of("Ei"), Some("e"));
        assert_eq!(plain_vowel_of("ja/o2"), Some("o"));
        assert_eq!(plain_vowel_of("ka"), None);
        assert_eq!(plain_vowel_of(""), None);
    }

    #[test]
    fn viseme_at_walks_a_phoneme_sequence() {
        // "k a" on note 0, "t" with no vowel on note 1, "s" on note 2, rest "-" without a note.
        let phonemes = vec![
            phoneme("k", 0, 60, Some(0)),
            phoneme("a", 60, 420, Some(0)),
            phoneme("t", 480, 480, Some(1)),
            phoneme("s", 960, 120, Some(2)),
            phoneme("o", 1080, 360, Some(2)),
            phoneme("-", 1440, 240, None),
        ];
        let expected = [
            (-1, None),
            (0, Some("a")),
            (59, Some("a")),
            (60, Some("a")),
            (479, Some("a")),
            (480, Some("a")),
            (960, Some("i")),
            (1080, Some("o")),
            (1500, Some("a")),
            (1680, None),
        ];
        for (tick, viseme) in expected {
            assert_eq!(viseme_at(&phonemes, tick), viseme, "{tick}");
        }
    }

    #[test]
    fn lead_tick_is_80_ms_ahead() {
        let mut axis = TimeAxis::default();
        axis.build_segments(480, &[UTimeSignature::new(0, 4, 4)], &[UTempo::new(0, 120.0)]);
        // 120 BPM: 1 ms is 0.96 ticks, so 80 ms is 76.8 ticks, rounded to 77.
        assert_eq!(lead_tick(&axis, 0), 77);
        assert_eq!(lead_tick(&axis, 480), 557);
    }
}
