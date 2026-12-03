//! The lyric conditioning of AutoPitchEdit.cs: phoneme normalization, phoneme classes and note
//! edge classes. These must match the Python side the model was trained with.

use std::sync::OnceLock;

pub(crate) const EDGE_VOWEL_START_CONSONANT_END: i32 = 0;
pub(crate) const EDGE_VOWEL_START_VOWEL_END: i32 = 1;
pub(crate) const EDGE_CONSONANT_START_CONSONANT_END: i32 = 2;
pub(crate) const EDGE_CONSONANT_START_VOWEL_END: i32 = 3;
pub(crate) const EDGE_REST: i32 = 4;
pub(crate) const EDGE_NOISE: i32 = 5;
pub(crate) const EDGE_OTHER: i32 = 6;
pub(crate) const EDGE_CLASS_COUNT: i32 = 7;
pub(crate) const CLASS_COUNT: i32 = 11;

const SYM_UNKNOWN: i32 = 0;
const SYM_VOWEL: i32 = 1;
const SYM_CONSONANT: i32 = 2;

const PROTECTED_TOKENS: &[&str] = &["<pad>", "R", "br", "bre", "cl", "vf", "hh", "iR", "ahh", "ihh", "uhh", "ohh", "ehh", "+"];
const REST_TOKENS: &[&str] = &["", "R", "SP", "R2", "R吸", "R裏", "R・", ".hh", "hh", ".h", "・"];
const NOISE_TOKENS: &[&str] = &["br", "bre", "cl", "vf", "iR", "ahh", "ihh", "uhh", "ohh", "ehh", "AP", "吸", "R囁"];
const VOWEL_TOKENS: &[&str] = &["あ", "い", "う", "え", "お", "ぁ", "ぃ", "ぅ", "ぇ", "ぉ", "を", "うぉ", "うぃ", "うぇ", "いぇ", "+"];
const NASAL_PREFIXES: &[&str] = &["ん", "な", "に", "ぬ", "ね", "の", "ま", "み", "む", "め", "も", "n", "m"];
const LIQUID_PREFIXES: &[&str] = &["ら", "り", "る", "れ", "ろ", "l", "r"];
const SIBILANT_PREFIXES: &[&str] = &[
    "さ", "し", "す", "せ", "そ", "ざ", "じ", "ず", "ぜ", "ぞ", "しゃ", "しゅ", "しょ", "じゃ", "じゅ", "じょ", "すぃ", "ずぃ", "s", "S", "sh", "SH",
];
const AFFRICATE_PREFIXES: &[&str] = &[
    "ち", "つ", "ちゃ", "ちゅ", "ちょ", "ちぇ", "てぃ", "とぅ", "てゅ", "つぁ", "つぃ", "つぇ", "つぉ", "ぢ", "づ", "ぢゃ", "ぢゅ", "ぢょ", "っ", "ts", "CH",
];
const STOP_PREFIXES: &[&str] = &[
    "か", "き", "く", "け", "こ", "が", "ぎ", "ぐ", "げ", "ご", "た", "て", "と", "だ", "で", "ど", "てぃ", "とぅ", "でぃ", "どぅ", "ぱ", "ぴ",
    "ぷ", "ぺ", "ぽ", "ば", "び", "ぶ", "べ", "ぼ", "t", "k", "p", "b", "d", "g", "T", "K", "P", "B", "D", "G",
];
const FRICATIVE_PREFIXES: &[&str] = &["は", "ひ", "ふ", "へ", "ほ", "ふぁ", "ふぃ", "ふぇ", "ふぉ", "f", "h", "F", "H", "ゔ", "ゔぃ"];
const GLIDE_PREFIXES: &[&str] = &["や", "ゆ", "よ", "わ", "ゐ", "ゑ", "ゃ", "ゅ", "ょ", "ゎ", "ky", "KY"];

const EN_VOWELS: &str = "aeiouy";
const RU_VOWELS: &str = "аеёиоуыэюя";
const KANA_VOWELS: &str = "あいうえおぁぃぅぇぉをゐゑアイウエオ+";
const KANA_CONSONANT_END: &str = "んっンッ";

const ARPABET_VOWELS: &[&str] =
    &["AA", "AE", "AH", "AO", "AW", "AX", "AXR", "AY", "EH", "ER", "EY", "IH", "IX", "IY", "OW", "OY", "UH", "UW", "UX"];
const ARPABET_CONSONANTS: &[&str] = &[
    "B", "CH", "D", "DH", "DX", "EL", "EM", "EN", "F", "G", "HH", "JH", "K", "L", "M", "N", "NG", "NX", "P", "Q", "R", "S", "SH", "T", "TH", "V",
    "W", "WH", "Y", "Z", "ZH",
];

const ROMAJI_TO_HIRAGANA: &[(&str, &str)] = &[
    ("a", "あ"), ("i", "い"), ("u", "う"), ("e", "え"), ("o", "お"),
    ("ka", "か"), ("ki", "き"), ("ku", "く"), ("ke", "け"), ("ko", "こ"),
    ("sa", "さ"), ("shi", "し"), ("su", "す"), ("se", "せ"), ("so", "そ"),
    ("ta", "た"), ("chi", "ち"), ("tsu", "つ"), ("te", "て"), ("to", "と"),
    ("na", "な"), ("ni", "に"), ("nu", "ぬ"), ("ne", "ね"), ("no", "の"),
    ("ha", "は"), ("hi", "ひ"), ("fu", "ふ"), ("he", "へ"), ("ho", "ほ"),
    ("ma", "ま"), ("mi", "み"), ("mu", "む"), ("me", "め"), ("mo", "も"),
    ("ya", "や"), ("yu", "ゆ"), ("yo", "よ"),
    ("ra", "ら"), ("ri", "り"), ("ru", "る"), ("re", "れ"), ("ro", "ろ"),
    ("wa", "わ"), ("wo", "を"), ("n", "ん"),
    ("ga", "が"), ("gi", "ぎ"), ("gu", "ぐ"), ("ge", "げ"), ("go", "ご"),
    ("za", "ざ"), ("ji", "じ"), ("zu", "ず"), ("ze", "ぜ"), ("zo", "ぞ"),
    ("da", "だ"), ("de", "で"), ("do", "ど"),
    ("ba", "ば"), ("bi", "び"), ("bu", "ぶ"), ("be", "べ"), ("bo", "ぼ"),
    ("pa", "ぱ"), ("pi", "ぴ"), ("pu", "ぷ"), ("pe", "ぺ"), ("po", "ぽ"),
    ("kya", "きゃ"), ("kyu", "きゅ"), ("kyo", "きょ"),
    ("gya", "ぎゃ"), ("gyu", "ぎゅ"), ("gyo", "ぎょ"),
    ("sha", "しゃ"), ("shu", "しゅ"), ("sho", "しょ"),
    ("cha", "ちゃ"), ("chu", "ちゅ"), ("cho", "ちょ"),
    ("ja", "じゃ"), ("ju", "じゅ"), ("jo", "じょ"),
    ("nya", "にゃ"), ("nyu", "にゅ"), ("nyo", "にょ"),
    ("rya", "りゃ"), ("ryu", "りゅ"), ("ryo", "りょ"),
    ("ye", "いぇ"), ("tei", "てい"), ("ti", "てぃ"), ("tu", "とぅ"),
    ("fa", "ふぁ"), ("fi", "ふぃ"), ("fe", "ふぇ"), ("fo", "ふぉ"),
    ("+", "+"),
];

/// The prefix -> class table, longest prefix first, the group order breaking ties.
fn prefix_table() -> &'static [(&'static str, i32)] {
    static TABLE: OnceLock<Vec<(&'static str, i32)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let groups: [(i32, &[&'static str]); 7] = [
            (1, NASAL_PREFIXES),
            (2, LIQUID_PREFIXES),
            (3, SIBILANT_PREFIXES),
            (6, AFFRICATE_PREFIXES),
            (4, STOP_PREFIXES),
            (5, FRICATIVE_PREFIXES),
            (7, GLIDE_PREFIXES),
        ];
        let mut entries: Vec<(&'static str, i32)> = Vec::new();
        for (class, prefixes) in groups {
            for &prefix in prefixes {
                if !prefix.is_empty() && !entries.iter().any(|e| e.0 == prefix) {
                    entries.push((prefix, class));
                }
            }
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.0.encode_utf16().count()));
        entries
    })
}

fn is_blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn is_kana(ch: char) -> bool {
    matches!(ch as u32, 0x3040..=0x309F | 0x30A0..=0x30FF)
}

/// `ExtractPrimaryLyricToken`: the second space-separated word when there is one.
pub(crate) fn extract_primary_lyric_token(lyric: &str) -> String {
    if is_blank(lyric) {
        return String::new();
    }
    let token = lyric.trim();
    let parts: Vec<&str> = token.split(' ').filter(|p| !p.is_empty()).collect();
    if token.contains(' ') && parts.len() > 1 {
        return parts[1].trim().to_string();
    }
    token.trim().to_string()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Marker {
    Continue,
    New,
    Single,
}

fn parse_syllable_marker(lyric: &str) -> (Marker, String) {
    let token = extract_primary_lyric_token(lyric);
    if let Some(rest) = token.strip_prefix("+~") {
        return (Marker::Continue, rest.trim().to_string());
    }
    if let Some(rest) = token.strip_prefix('-') {
        return (Marker::Continue, rest.trim().to_string());
    }
    if let Some(rest) = token.strip_prefix('+') {
        if rest.is_empty() {
            return (Marker::New, "+".into());
        }
        return (Marker::New, rest.trim().to_string());
    }
    (Marker::Single, token)
}

/// Removes the non-greedy matches of `open.*?close`.
fn remove_enclosed(text: &str, open: char, close: char) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        let Some(len) = rest[start + open.len_utf8()..].find(close) else {
            break;
        };
        out.push_str(&rest[..start]);
        rest = &rest[start + open.len_utf8() + len + close.len_utf8()..];
    }
    out.push_str(rest);
    out
}

fn is_allowed_char(c: char) -> bool {
    matches!(c as u32, 0x0400..=0x04FF | 0x3040..=0x309F | 0x30A0..=0x30FF | 0x4E00..=0x9FFF | 0x3000..=0x303F) || c.is_ascii_alphabetic()
}

fn try_romaji_to_hiragana(token: &str) -> Option<&'static str> {
    if is_blank(token) || token.chars().any(char::is_uppercase) {
        return None;
    }
    let lower = token.to_lowercase();
    ROMAJI_TO_HIRAGANA.iter().find(|(romaji, _)| *romaji == lower).map(|(_, kana)| *kana)
}

/// `NormalizePhoneme`: the token the vocabulary and phoneme classes are keyed by.
pub(crate) fn normalize_phoneme(lyric: &str) -> String {
    if is_blank(lyric) {
        return "R".into();
    }
    let mut token = extract_primary_lyric_token(lyric);
    if let Some(rest) = token.strip_prefix("+~") {
        token = rest.trim().to_string();
    } else if let Some(rest) = token.strip_prefix('-') {
        token = rest.trim().to_string();
    } else if token.len() > 1 {
        if let Some(rest) = token.strip_prefix('+') {
            token = rest.trim().to_string();
        }
    }
    if is_blank(&token) {
        return "R".into();
    }
    token = remove_enclosed(&token, '[', ']');
    token = remove_enclosed(&token, '(', ')');
    token = token.trim().to_string();
    if PROTECTED_TOKENS.contains(&token.as_str()) {
        return token;
    }
    if token == ".hh" || token == "hh" {
        return "hh".into();
    }
    if token.chars().any(|c| matches!(c as u32, 0x30A1..=0x30F6)) {
        token = token
            .chars()
            .map(|c| if matches!(c as u32, 0x30A1..=0x30F6) { char::from_u32(c as u32 - 0x60).unwrap() } else { c })
            .collect();
    }
    if let Some(kana) = try_romaji_to_hiragana(&token) {
        return kana.into();
    }
    token.retain(|c| !matches!(c, '[' | ']' | '"' | '\'' | '`'));
    token.retain(is_allowed_char);
    let token = token.trim().to_string();
    if let Some(kana) = try_romaji_to_hiragana(&token) {
        return kana.into();
    }
    token
}

fn is_rest_token(token: &str) -> bool {
    let t = token.trim();
    t.is_empty() || REST_TOKENS.contains(&t) || REST_TOKENS.iter().any(|r| r.to_lowercase() == t.to_lowercase())
}

fn is_noise_token(token: &str) -> bool {
    let t = token.trim();
    !t.is_empty() && (NOISE_TOKENS.contains(&t) || NOISE_TOKENS.iter().any(|r| r.to_lowercase() == t.to_lowercase()))
}

/// `ClassifyPhoneme`: 0 vowel .. 7 glide, 8 noise, 9 rest, 10 other.
pub(crate) fn classify_phoneme(token: &str) -> i32 {
    if is_rest_token(token) {
        return 9;
    }
    if is_noise_token(token) {
        return 8;
    }
    if VOWEL_TOKENS.contains(&token) {
        return 0;
    }
    if token == "ん" {
        return 1;
    }
    if !token.is_empty() {
        if let Some((_, class)) = prefix_table().iter().find(|(prefix, _)| token.starts_with(prefix)) {
            return *class;
        }
    }
    10
}

/// `ConditioningRestId`: the id of frames without a note.
pub(crate) fn conditioning_rest_id(lyric_conditioning: &str) -> i64 {
    const REST: i64 = 9;
    match lyric_conditioning {
        "class" => REST,
        "edge" => EDGE_REST as i64,
        "edge_class" => REST * CLASS_COUNT as i64 + REST,
        "class_edge" => REST * EDGE_CLASS_COUNT as i64 + EDGE_REST as i64,
        _ => 0,
    }
}

fn char_kind(ch: char) -> i32 {
    let lower = ch.to_lowercase().next().unwrap_or(ch);
    if EN_VOWELS.contains(lower) || RU_VOWELS.contains(lower) || KANA_VOWELS.contains(ch) || ch == '+' {
        return SYM_VOWEL;
    }
    if ch.is_alphabetic() || is_kana(ch) {
        SYM_CONSONANT
    } else {
        SYM_UNKNOWN
    }
}

fn try_arpabet_kinds(token: &str) -> Option<(i32, i32)> {
    let parts: Vec<&str> = token.split(|c: char| c.is_whitespace() || matches!(c, '/' | '_' | '-')).filter(|p| !p.trim().is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mut kinds = Vec::with_capacity(parts.len());
    for part in parts {
        let phone = part.trim_end_matches(|c: char| c.is_ascii_digit()).to_uppercase();
        if ARPABET_VOWELS.contains(&phone.as_str()) {
            kinds.push(SYM_VOWEL);
        } else if ARPABET_CONSONANTS.contains(&phone.as_str()) {
            kinds.push(SYM_CONSONANT);
        } else {
            return None;
        }
    }
    Some((kinds[0], kinds[kinds.len() - 1]))
}

fn try_kana_kinds(token: &str) -> Option<(i32, i32)> {
    let kana: Vec<char> = token.chars().filter(|c| is_kana(*c)).collect();
    let (first, last) = (*kana.first()?, *kana.last()?);
    let start = if KANA_VOWELS.contains(first) { SYM_VOWEL } else { SYM_CONSONANT };
    let end = if KANA_CONSONANT_END.contains(last) { SYM_CONSONANT } else { SYM_VOWEL };
    Some((start, end))
}

fn edge_kind(token: &str, start: bool) -> i32 {
    if let Some((first, last)) = try_arpabet_kinds(token).or_else(|| try_kana_kinds(token)) {
        return if start { first } else { last };
    }
    let letters: Vec<char> = token.chars().filter(|&c| c.is_alphabetic() || is_kana(c) || c == '+').collect();
    let letter = if start { letters.first() } else { letters.last() };
    letter.map_or(SYM_UNKNOWN, |&c| char_kind(c))
}

/// `ClassifyNoteEdge`: how a syllable starts and ends.
pub(crate) fn classify_note_edge(start_token: &str, end_token: &str) -> i32 {
    let (s, e) = (start_token.trim(), end_token.trim());
    if is_rest_token(s) && is_rest_token(e) {
        return EDGE_REST;
    }
    if is_noise_token(s) || is_noise_token(e) {
        return EDGE_NOISE;
    }
    match (edge_kind(s, true), edge_kind(e, false)) {
        (SYM_VOWEL, SYM_CONSONANT) => EDGE_VOWEL_START_CONSONANT_END,
        (SYM_VOWEL, SYM_VOWEL) => EDGE_VOWEL_START_VOWEL_END,
        (SYM_CONSONANT, SYM_CONSONANT) => EDGE_CONSONANT_START_CONSONANT_END,
        (SYM_CONSONANT, SYM_VOWEL) => EDGE_CONSONANT_START_VOWEL_END,
        _ => EDGE_OTHER,
    }
}

pub(crate) fn classify_note_edge_class(start_token: &str, end_token: &str) -> i32 {
    classify_phoneme(start_token) * CLASS_COUNT + classify_phoneme(end_token)
}

/// Groups notes into syllables by their `+`, `+~` and `-` markers and gives every note of a
/// syllable the class of its first and last tokens (`BuildEdgeIdsForNotes`, `BuildEdgeClassIdsForNotes`).
pub(crate) fn build_edge_ids(lyrics: &[&str], classify: fn(&str, &str) -> i32, default_id: i32) -> Vec<i32> {
    let parsed: Vec<(Marker, String)> = lyrics.iter().map(|l| parse_syllable_marker(l)).collect();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for (i, (marker, _)) in parsed.iter().enumerate() {
        match marker {
            Marker::Continue => {
                if !current.is_empty() {
                    current.push(i);
                } else if let Some(last) = groups.last_mut() {
                    last.push(i);
                } else {
                    current.push(i);
                }
            }
            Marker::New => {
                if !current.is_empty() {
                    groups.push(std::mem::take(&mut current));
                }
                current.push(i);
            }
            Marker::Single => {
                if !current.is_empty() {
                    groups.push(std::mem::take(&mut current));
                }
                groups.push(vec![i]);
            }
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    let mut ids = vec![default_id; lyrics.len()];
    for group in groups {
        let mut start_token: Option<String> = None;
        let mut end_token: Option<String> = None;
        for &i in &group {
            let core = &parsed[i].1;
            let source = if is_blank(core) { extract_primary_lyric_token(lyrics[i]) } else { core.clone() };
            let token = normalize_phoneme(&source);
            if is_blank(&token) {
                continue;
            }
            if start_token.is_none() {
                start_token = Some(token.clone());
            }
            end_token = Some(token);
        }
        let start = start_token.unwrap_or_else(|| "R".into());
        let end = end_token.unwrap_or_else(|| start.clone());
        let id = classify(&start, &end);
        for &i in &group {
            ids[i] = id;
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_follows_the_original_rules() {
        assert_eq!(normalize_phoneme(""), "R");
        assert_eq!(normalize_phoneme("ka"), "か");
        assert_eq!(normalize_phoneme("カ"), "か");
        assert_eq!(normalize_phoneme("a ka"), "か");
        assert_eq!(normalize_phoneme("+~a"), "あ");
        assert_eq!(normalize_phoneme("-"), "R");
        assert_eq!(normalize_phoneme("+"), "+");
        assert_eq!(normalize_phoneme("la[la]"), "la");
        assert_eq!(normalize_phoneme("la[l a]"), "あ");
        assert_eq!(normalize_phoneme("Ka"), "Ka");
        assert_eq!(normalize_phoneme(".hh"), "hh");
        assert_eq!(normalize_phoneme("\"shi\""), "し");
    }

    #[test]
    fn longer_prefixes_win_over_earlier_groups() {
        assert_eq!(classify_phoneme("つぁ"), 6);
        assert_eq!(classify_phoneme("ts"), 6);
        assert_eq!(classify_phoneme("kya"), 7);
        assert_eq!(classify_phoneme("か"), 4);
        assert_eq!(classify_phoneme("あ"), 0);
        assert_eq!(classify_phoneme("ん"), 1);
        assert_eq!(classify_phoneme("br"), 8);
        assert_eq!(classify_phoneme("SP"), 9);
        assert_eq!(classify_phoneme("xyz"), 10);
    }

    #[test]
    fn edges_classify_arpabet_kana_and_letters() {
        assert_eq!(classify_note_edge("AA1 N", "AA1 N"), EDGE_VOWEL_START_CONSONANT_END);
        assert_eq!(classify_note_edge("か", "ん"), EDGE_CONSONANT_START_CONSONANT_END);
        assert_eq!(classify_note_edge("あ", "あ"), EDGE_VOWEL_START_VOWEL_END);
        assert_eq!(classify_note_edge("R", "R"), EDGE_REST);
        assert_eq!(classify_note_edge("br", "a"), EDGE_NOISE);
        assert_eq!(classify_note_edge("123", "123"), EDGE_OTHER);
        assert_eq!(conditioning_rest_id("class_edge"), 9 * 7 + 4);
    }

    #[test]
    fn syllable_groups_share_the_edge_of_their_first_and_last_tokens() {
        let ids = build_edge_ids(&["+ka", "-n", "a", "+~", "R"], classify_note_edge, EDGE_REST);
        let cc = EDGE_CONSONANT_START_CONSONANT_END;
        let vc = EDGE_VOWEL_START_CONSONANT_END;
        assert_eq!(ids, [cc, cc, vc, vc, EDGE_REST]);
    }
}
