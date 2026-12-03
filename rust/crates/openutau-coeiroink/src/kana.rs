//! C# `CoeiroinkKana`: lyrics as COEIROINK moras, from kana or romaji tokens.

use std::collections::HashMap;
use std::fmt;

use once_cell::sync::Lazy;
use regex::Regex;
use unicode_normalization::UnicodeNormalization;

pub const GEMINATE: &str = "cl";
pub const NASAL: &str = "N";
pub const PAUSE_PHONEME: &str = "pau";

const VOWEL_TOKENS: [&str; 5] = ["a", "i", "u", "e", "o"];
const CONSONANT_TOKENS: [&str; 30] = [
    "k", "s", "sh", "t", "ch", "ts", "n", "h", "f", "m", "y", "r", "w", "g", "z", "j", "d", "b", "p", "v", "ky", "gy", "ny", "hy", "my", "by", "py",
    "ry", "dy", "ty",
];
const PALATAL_CONSONANTS: [&str; 10] = ["ky", "gy", "ny", "hy", "my", "by", "py", "ry", "dy", "ty"];

static ROMAJI: Lazy<Regex> = Lazy::new(|| Regex::new("^(ky|gy|ny|hy|my|by|py|ry|dy|ty|sh|ch|ts|[kstnhfmyrwgzjdbpv])?([aiueo])$").unwrap());

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoeiroinkMora {
    pub consonant: Option<String>,
    pub vowel: String,
}

impl CoeiroinkMora {
    pub fn new(consonant: Option<&str>, vowel: &str) -> Self {
        CoeiroinkMora { consonant: consonant.filter(|c| !c.is_empty()).map(String::from), vowel: vowel.into() }
    }

    pub fn is_geminate(&self) -> bool {
        self.vowel == GEMINATE
    }
}

impl fmt::Display for CoeiroinkMora {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.consonant {
            None => f.write_str(&self.vowel),
            Some(c) => write!(f, "{c} {}", self.vowel),
        }
    }
}

type Table = HashMap<String, (Option<&'static str>, &'static str)>;

/// Kana in the order C# fills its dictionary, which `AllKana` lists.
static TABLE: Lazy<(Table, Vec<String>)> = Lazy::new(build_table);

fn build_table() -> (Table, Vec<String>) {
    let mut map: Table = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut set = |key: String, value: (Option<&'static str>, &'static str)| {
        if !map.contains_key(&key) {
            order.push(key.clone());
        }
        map.insert(key, value);
    };
    let rows: [(Option<&'static str>, &str); 15] = [
        (None, "あいうえお"),
        (Some("k"), "かきくけこ"),
        (Some("s"), "さしすせそ"),
        (Some("t"), "たちつてと"),
        (Some("n"), "なにぬねの"),
        (Some("h"), "はひふへほ"),
        (Some("m"), "まみむめも"),
        (Some("y"), "や-ゆ-よ"),
        (Some("r"), "らりるれろ"),
        (Some("w"), "わ---を"),
        (Some("g"), "がぎぐげご"),
        (Some("z"), "ざじずぜぞ"),
        (Some("d"), "だぢづでど"),
        (Some("b"), "ばびぶべぼ"),
        (Some("p"), "ぱぴぷぺぽ"),
    ];
    for (consonant, kana) in rows {
        for (i, c) in kana.chars().enumerate().take(5) {
            if c != '-' {
                set(c.to_string(), (consonant, VOWEL_TOKENS[i]));
            }
        }
    }
    for (kana, value) in [
        ("を", (None, "o")),
        ("し", (Some("sh"), "i")),
        ("ち", (Some("ch"), "i")),
        ("つ", (Some("ts"), "u")),
        ("ふ", (Some("f"), "u")),
        ("じ", (Some("j"), "i")),
        ("ぢ", (Some("j"), "i")),
        ("づ", (Some("z"), "u")),
        ("ゔ", (Some("v"), "u")),
        ("ゐ", (None, "i")),
        ("ゑ", (None, "e")),
    ] {
        set(kana.into(), value);
    }
    let small_vowels = [('ぁ', "a"), ('ぃ', "i"), ('ぅ', "u"), ('ぇ', "e"), ('ぉ', "o")];
    let small_ya = [('ゃ', "a"), ('ゅ', "u"), ('ょ', "o")];
    for (small, vowel) in small_vowels {
        set(small.to_string(), (None, vowel));
    }
    set("ゃ".into(), (Some("y"), "a"));
    set("ゅ".into(), (Some("y"), "u"));
    set("ょ".into(), (Some("y"), "o"));
    set("ゎ".into(), (Some("w"), "a"));
    let palatal = [
        ('き', "ky"),
        ('し', "sh"),
        ('ち', "ch"),
        ('に', "ny"),
        ('ひ', "hy"),
        ('み', "my"),
        ('り', "ry"),
        ('ぎ', "gy"),
        ('じ', "j"),
        ('ぢ', "j"),
        ('び', "by"),
        ('ぴ', "py"),
        ('て', "ty"),
        ('で', "dy"),
        ('ゔ', "v"),
    ];
    for (base, consonant) in palatal {
        for (small, vowel) in small_ya {
            set(format!("{base}{small}"), (Some(consonant), vowel));
        }
    }
    for (base, consonant) in palatal {
        for (small, vowel) in small_vowels {
            let consonant = match consonant {
                "ty" => "t",
                "dy" => "d",
                c => c,
            };
            set(format!("{base}{small}"), (Some(consonant), vowel));
        }
    }
    for (small, vowel) in small_vowels {
        set(format!("ふ{small}"), (Some("f"), vowel));
        set(format!("つ{small}"), (Some("ts"), vowel));
        set(format!("う{small}"), (Some("w"), vowel));
        set(format!("く{small}"), (Some("k"), vowel));
        set(format!("ぐ{small}"), (Some("g"), vowel));
    }
    set("とぅ".into(), (Some("t"), "u"));
    set("どぅ".into(), (Some("d"), "u"));
    set("いぇ".into(), (Some("y"), "e"));
    (map, order)
}

/// `Canonical`: the spelling COEIROINK's tokens use for a consonant and vowel.
pub fn canonical(consonant: Option<&str>, vowel: &str) -> CoeiroinkMora {
    let Some(consonant) = consonant else {
        return CoeiroinkMora::new(None, vowel);
    };
    match (consonant, vowel) {
        ("y", "i") | ("w", "u") => return CoeiroinkMora::new(None, vowel),
        ("s", "i") => return CoeiroinkMora::new(Some("sh"), vowel),
        ("z", "i") => return CoeiroinkMora::new(Some("j"), vowel),
        ("h", "u") => return CoeiroinkMora::new(Some("f"), vowel),
        _ => {}
    }
    if vowel == "i" && PALATAL_CONSONANTS.contains(&consonant) {
        return CoeiroinkMora::new(Some(&consonant[..1]), vowel);
    }
    CoeiroinkMora::new(Some(consonant), vowel)
}

pub fn is_consonant_token(text: &str) -> bool {
    CONSONANT_TOKENS.contains(&text.trim())
}

pub fn default_consonant_ms(consonant: &str) -> f64 {
    match consonant {
        "k" | "t" | "p" | "g" | "d" | "b" => 50.0,
        "ch" | "ts" => 100.0,
        "s" | "sh" | "h" | "f" | "z" | "j" | "hy" | "v" => 90.0,
        "y" | "w" => 50.0,
        _ => 65.0,
    }
}

/// `AllKana`: every kana of the table, then ん and っ.
pub fn all_kana() -> impl Iterator<Item = &'static str> {
    TABLE.1.iter().map(String::as_str).chain(["ん", "っ"])
}

/// Katakana ァ to ヶ as hiragana.
pub fn to_hiragana(text: &str) -> String {
    text.chars().map(|c| if ('ァ'..='ヶ').contains(&c) { char::from_u32(c as u32 - 0x60).unwrap_or(c) } else { c }).collect()
}

pub fn is_rest(lyric: &str) -> bool {
    let text = lyric.trim();
    text.is_empty() || ["R", "SP", "AP", "pau", "br"].iter().any(|r| text.eq_ignore_ascii_case(r))
}

pub fn is_extension(lyric: &str) -> bool {
    let text = lyric.trim();
    text == "ー" || text == "-" || text.starts_with('+')
}

/// `TryParse`: kana first, then romaji tokens.
pub fn try_parse(lyric: &str) -> Option<Vec<CoeiroinkMora>> {
    if lyric.trim().is_empty() {
        return None;
    }
    let text: String = lyric.nfkc().collect();
    let text = text.trim();
    try_parse_kana(&to_hiragana(text)).or_else(|| try_parse_tokens(&text.to_lowercase()))
}

fn try_parse_kana(text: &str) -> Option<Vec<CoeiroinkMora>> {
    let table = &TABLE.0;
    let chars: Vec<char> = text.chars().collect();
    let mut result: Vec<CoeiroinkMora> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == 'ん' {
            result.push(CoeiroinkMora::new(None, NASAL));
            i += 1;
            continue;
        }
        if c == 'っ' {
            result.push(CoeiroinkMora::new(None, GEMINATE));
            i += 1;
            continue;
        }
        if c == 'ー' {
            if let Some(last) = result.last().filter(|m| !m.is_geminate() && m.vowel != NASAL) {
                let vowel = last.vowel.clone();
                result.push(CoeiroinkMora::new(None, &vowel));
                i += 1;
                continue;
            }
        }
        if i + 1 < chars.len() {
            if let Some((consonant, vowel)) = table.get(&chars[i..i + 2].iter().collect::<String>()) {
                result.push(CoeiroinkMora::new(*consonant, vowel));
                i += 2;
                continue;
            }
        }
        let (consonant, vowel) = table.get(&c.to_string())?;
        result.push(CoeiroinkMora::new(*consonant, vowel));
        i += 1;
    }
    (!result.is_empty()).then_some(result)
}

fn try_parse_tokens(text: &str) -> Option<Vec<CoeiroinkMora>> {
    if text == "n" {
        return Some(vec![CoeiroinkMora::new(None, NASAL)]);
    }
    if let Some(caps) = ROMAJI.captures(&text.to_lowercase()) {
        return Some(vec![canonical(caps.get(1).map(|m| m.as_str()), &caps[2])]);
    }
    let mut result = Vec::new();
    let mut pending: Option<String> = None;
    for raw in text.split(' ').filter(|s| !s.is_empty()) {
        let part = if raw == NASAL { raw.to_string() } else { raw.to_lowercase() };
        if CONSONANT_TOKENS.contains(&part.as_str()) {
            if pending.is_some() {
                return None;
            }
            pending = Some(part);
        } else if VOWEL_TOKENS.contains(&part.as_str()) || part == NASAL || part == GEMINATE {
            let consonant = pending.take();
            result.push(if part == NASAL || part == GEMINATE {
                CoeiroinkMora::new(consonant.as_deref(), &part)
            } else {
                canonical(consonant.as_deref(), &part)
            });
        } else {
            return None;
        }
    }
    (pending.is_none() && !result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(lyric: &str) -> Option<Vec<String>> {
        try_parse(lyric).map(|moras| moras.iter().map(|m| m.to_string()).collect())
    }

    #[test]
    fn kana_parse_into_moras() {
        assert_eq!(parse("きゃっと").unwrap(), vec!["ky a", "cl", "t o"]);
        assert_eq!(parse("カー").unwrap(), vec!["k a", "a"]);
        assert_eq!(parse("ﾃｨ").unwrap(), vec!["t i"]);
        assert!(parse("んー").is_none());
        assert_eq!(parse("しぇ").unwrap(), vec!["sh e"]);
        assert_eq!(parse("でゅ").unwrap(), vec!["dy u"]);
        assert_eq!(parse("を").unwrap(), vec!["o"]);
    }

    #[test]
    fn romaji_tokens_are_canonical() {
        assert_eq!(parse("si").unwrap(), vec!["sh i"]);
        assert_eq!(parse("KYI").unwrap(), vec!["k i"]);
        assert_eq!(parse("yi").unwrap(), vec!["i"]);
        assert_eq!(parse("n").unwrap(), vec!["N"]);
        // TryParse lowercases before the tokens, so "N" reads as the consonant n.
        assert_eq!(parse("k a N cl").unwrap(), vec!["k a", "n cl"]);
        assert_eq!(parse("a cl").unwrap(), vec!["a", "cl"]);
        assert!(parse("k k a").is_none());
        assert!(parse("k").is_none());
        assert!(parse("xyz").is_none());
        assert!(parse("  ").is_none());
    }

    #[test]
    fn rests_extensions_and_consonant_lengths() {
        assert!(is_rest(" ap ") && is_rest("") && is_rest("Pau") && !is_rest("a"));
        assert!(is_extension("ー") && is_extension("+~") && !is_extension("あ"));
        assert_eq!(default_consonant_ms("ch"), 100.0);
        assert_eq!(default_consonant_ms("ky"), 65.0);
        assert!(is_consonant_token(" ty "));
        assert_eq!(to_hiragana("カタカナab"), "かたかなab");
    }

    #[test]
    fn all_kana_lists_the_table_in_order_then_n_and_sokuon() {
        let kana: Vec<&str> = all_kana().collect();

        assert_eq!(&kana[..3], &["あ", "い", "う"]);
        assert_eq!(&kana[kana.len() - 2..], &["ん", "っ"]);
        assert!(kana.contains(&"きゃ") && kana.contains(&"いぇ"));
    }
}
