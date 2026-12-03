//! UtauV's `KoreanCVPhonemizer` in `OpenUtau.Plugin.KoreanCplusV` ("KO C+V"): its own pronunciation
//! rules, a `kr-CpV-dict.yaml` override dictionary kept in the singer folder, and diphthong fallbacks.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use openutau_core::api::{Note, Phoneme, PhonemizerContext, PhonemizerResult};
use openutau_core::ustx::SingerRef;

use crate::base::{alt_suffix, attr_at, mapped_oto};
use crate::base::korean::{
    convert_romaji_note_to_hangeul, render_phonetic_hint, require_singer, KoreanInput, KoreanPhonemizer, KoreanProcess,
};

const HANGUL_SYLLABLE_START: u32 = 0xAC00;
const HANGUL_SYLLABLE_END: u32 = 0xD7A3;
const PRONUNCIATION_DICTIONARY_FILE_NAME: &str = "kr-CpV-dict.yaml";

const DEFAULT_PRONUNCIATION_DICTIONARY_TEXT: &str = "# Korean C+V pronunciation override dictionary\n\
# This file is created automatically in the singer folder.\n\
# Edit values when the automatic pronunciation rules sound unnatural.\n\
# Format: KoreanText: phoneme tokens\n\
# Initial consonants: g kk n d tt r m b pp s ss j jj ch k t p h y w\n\
# Vowels: a eo o u eu i e ya yeo yo yu yae ye wa we wo wi ui\n\
# Finals: K N T L M P NG\n\
entries:\n\
\x20 꽃잎: kk o T n i P\n\
\x20 꽃잎이: kk o T n i p i\n\
\x20 꽃잎은: kk o T n i p eu N\n\
\x20 꽃잎을: kk o T n i p eu L\n\
\x20 나뭇잎: n a M n u T n i P\n\
\x20 나뭇잎이: n a M n u T n i p i\n\
\x20 깻잎: kk e T n i P\n\
\x20 깻잎이: kk e T n i p i\n\
\x20 앞일: a M n i L\n\
\x20 앞일이: a M n i r i\n";

const INITIAL_JAMO_ORDER: [char; 19] =
    ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
const MEDIAL_JAMO_ORDER: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
];
const FINAL_JAMO_ORDER: [&str; 27] = [
    "ㄱ", "ㄲ", "ㄳ", "ㄴ", "ㄵ", "ㄶ", "ㄷ", "ㄹ", "ㄺ", "ㄻ", "ㄼ", "ㄽ", "ㄾ", "ㄿ", "ㅀ", "ㅁ", "ㅂ", "ㅄ", "ㅅ", "ㅆ", "ㅇ",
    "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
];

/// Semivowel, short vowel and main vowel a diphthong falls back to.
fn diphthong_fallback(vowel: &str) -> Option<(Option<&'static str>, &'static str, &'static str)> {
    Some(match vowel {
        "ya" => (Some("y"), "i", "a"),
        "yeo" => (Some("y"), "i", "eo"),
        "yo" => (Some("y"), "i", "o"),
        "yu" => (Some("y"), "i", "u"),
        "yae" => (Some("y"), "i", "e"),
        "ye" => (Some("y"), "i", "e"),
        "wa" => (Some("w"), "u", "a"),
        "we" => (Some("w"), "u", "e"),
        "wo" => (Some("w"), "u", "eo"),
        "wi" => (Some("w"), "u", "i"),
        "ui" => (None, "eu", "i"),
        _ => return None,
    })
}

fn initial_consonant(jamo: char) -> &'static str {
    match jamo {
        'ㄱ' => "- g",
        'ㄴ' => "- n",
        'ㄷ' => "- d",
        'ㄹ' => "- r",
        'ㅁ' => "- m",
        'ㅂ' => "- b",
        'ㅅ' => "- s",
        'ㅈ' => "- j",
        'ㅊ' => "- ch",
        'ㅋ' => "- k",
        'ㅌ' => "- t",
        'ㅍ' => "- p",
        'ㅎ' => "- h",
        'ㄲ' => "- kk",
        'ㄸ' => "- tt",
        'ㅃ' => "- pp",
        'ㅆ' => "- ss",
        'ㅉ' => "- jj",
        _ => "",
    }
}

fn medial_vowel(jamo: char) -> &'static str {
    match jamo {
        'ㅑ' => "- ya",
        'ㅕ' => "- yeo",
        'ㅛ' => "- yo",
        'ㅠ' => "- yu",
        'ㅒ' => "- yae",
        'ㅖ' => "- ye",
        'ㅘ' => "- wa",
        'ㅙ' | 'ㅚ' | 'ㅞ' => "- we",
        'ㅝ' => "- wo",
        'ㅟ' => "- wi",
        'ㅢ' => "- ui",
        'ㅏ' => "- a",
        'ㅓ' => "- eo",
        'ㅗ' => "- o",
        'ㅜ' => "- u",
        'ㅡ' => "- eu",
        'ㅣ' => "- i",
        'ㅔ' | 'ㅐ' => "- e",
        _ => "",
    }
}

/// `finalConsonantsOnly`: the final alias of a final jamo, or the text itself.
fn final_alias(final_: &str) -> &str {
    match final_ {
        "ㄱ" | "ㄲ" | "ㄳ" | "ㅋ" | "ㄺ" => "K",
        "ㄴ" | "ㄵ" | "ㄶ" => "N",
        "ㄷ" | "ㅅ" | "ㅆ" | "ㅈ" | "ㅊ" | "ㅌ" | "ㅎ" => "T",
        "ㄹ" | "ㄼ" | "ㄽ" | "ㄾ" | "ㅀ" => "L",
        "ㅁ" | "ㄻ" => "M",
        "ㅂ" | "ㅄ" | "ㅍ" | "ㄿ" => "P",
        "ㅇ" => "NG",
        other => other,
    }
}

#[derive(Clone, Copy)]
struct HangulSyllable {
    initial_jamo: char,
    medial_jamo: char,
    initial: &'static str,
    medial: &'static str,
    final_: Option<&'static str>,
}

#[derive(Clone, Default, Debug, PartialEq)]
struct PronouncedSyllable {
    initial: String,
    medial: String,
    final_: String,
}

fn decompose_hangul(text: &str) -> Vec<HangulSyllable> {
    text.chars()
        .filter(|c| (HANGUL_SYLLABLE_START..=HANGUL_SYLLABLE_END).contains(&(*c as u32)))
        .map(|c| {
            let unicode = c as u32 - HANGUL_SYLLABLE_START;
            let initial = INITIAL_JAMO_ORDER[(unicode / (21 * 28)) as usize];
            let medial = MEDIAL_JAMO_ORDER[((unicode % (21 * 28)) / 28) as usize];
            let final_ = unicode % 28;
            HangulSyllable {
                initial_jamo: initial,
                medial_jamo: medial,
                initial: initial_consonant(initial),
                medial: medial_vowel(medial),
                final_: (final_ > 0).then(|| FINAL_JAMO_ORDER[final_ as usize - 1]),
            }
        })
        .collect()
}

fn apply_pronunciation_rules(
    syllables: &[HangulSyllable],
    prev_context: Option<HangulSyllable>,
    next_context: Option<HangulSyllable>,
) -> Vec<PronouncedSyllable> {
    (0..syllables.len())
        .map(|i| {
            let current = &syllables[i];
            let prev = if i > 0 { Some(syllables[i - 1]) } else { prev_context };
            let next = syllables.get(i + 1).copied().or(next_context);
            PronouncedSyllable {
                initial: pronounced_initial(current, prev.as_ref()).to_string(),
                medial: current.medial.to_string(),
                final_: pronounced_final(current, next.as_ref()).to_string(),
            }
        })
        .collect()
}

fn pronounced_initial(current: &HangulSyllable, prev: Option<&HangulSyllable>) -> &'static str {
    let Some(prev_final) = prev.and_then(|p| p.final_).filter(|f| !f.is_empty()) else {
        return current.initial;
    };
    let current_initial = current.initial_jamo;

    if current_initial == 'ㅇ' {
        return liaison_initial(prev_final, current.medial_jamo).unwrap_or(current.initial);
    }
    if current_initial == 'ㅎ' {
        return aspirated_initial_from_h(prev_final).unwrap_or(current.initial);
    }
    if is_h_final(prev_final) {
        if let Some(initial) = aspirated_initial_by_final_h(current_initial) {
            return initial;
        }
    }
    if is_liquid_final(prev_final) && current_initial == 'ㄴ' {
        return "- r";
    }
    if current_initial == 'ㄹ' && is_rieul_to_nieun_environment(prev_final) {
        return "- n";
    }
    if is_tensing_final(prev_final) {
        if let Some(initial) = tensed_initial(current_initial) {
            return initial;
        }
    }
    current.initial
}

fn pronounced_final(current: &HangulSyllable, next: Option<&HangulSyllable>) -> &'static str {
    let Some(final_) = current.final_.filter(|f| !f.is_empty()) else {
        return "";
    };
    let Some(next) = next else {
        return final_alias(final_);
    };

    let next_initial = next.initial_jamo;
    if next_initial == 'ㅇ' {
        return final_before_silent_initial(final_);
    }
    if next_initial == 'ㅎ' {
        return final_before_following_h(final_);
    }
    if is_h_final(final_) {
        if matches!(next_initial, 'ㄱ' | 'ㄷ' | 'ㅈ' | 'ㅅ') {
            return final_alias_without_h(final_);
        }
        if next_initial == 'ㄴ' {
            return if final_ == "ㅀ" { "L" } else { "N" };
        }
    }
    if next_initial == 'ㄴ' || next_initial == 'ㅁ' {
        if is_velar_stop_final(final_) {
            return "NG";
        }
        if is_coronal_stop_final(final_) {
            return "N";
        }
        if is_bilabial_stop_final(final_) {
            return "M";
        }
    }
    if next_initial == 'ㄹ' {
        if is_velar_stop_final(final_) {
            return "NG";
        }
        if is_bilabial_stop_final(final_) {
            return "M";
        }
        if is_n_final(final_) {
            return "L";
        }
    }
    final_alias(final_)
}

/// `TryGetLiaisonInitial`; ㅎ links with an empty initial.
fn liaison_initial(final_: &str, medial: char) -> Option<&'static str> {
    if medial == 'ㅣ' {
        if final_ == "ㄷ" {
            return Some("- j");
        }
        if final_ == "ㅌ" || final_ == "ㄾ" {
            return Some("- ch");
        }
    }
    Some(match final_ {
        "ㄱ" | "ㄺ" => "- g",
        "ㄲ" => "- kk",
        "ㄳ" | "ㄽ" | "ㅄ" | "ㅆ" => "- ss",
        "ㄴ" | "ㄶ" => "- n",
        "ㄵ" | "ㅈ" => "- j",
        "ㄷ" => "- d",
        "ㄹ" | "ㅀ" => "- r",
        "ㄻ" | "ㅁ" => "- m",
        "ㄼ" | "ㅂ" => "- b",
        "ㄾ" | "ㅌ" => "- t",
        "ㄿ" | "ㅍ" => "- p",
        "ㅅ" => "- s",
        "ㅊ" => "- ch",
        "ㅋ" => "- k",
        "ㅎ" => "",
        _ => return None,
    })
}

fn final_before_silent_initial(final_: &str) -> &'static str {
    match final_ {
        "ㄳ" => "K",
        "ㄵ" => "N",
        "ㄺ" | "ㄻ" | "ㄼ" | "ㄽ" | "ㄾ" | "ㄿ" => "L",
        "ㅄ" => "P",
        "ㅇ" => "NG",
        _ => "",
    }
}

fn aspirated_initial_from_h(final_: &str) -> Option<&'static str> {
    match final_ {
        "ㄱ" | "ㄲ" | "ㅋ" | "ㄳ" | "ㄺ" => Some("- k"),
        "ㄷ" | "ㅅ" | "ㅆ" | "ㅈ" | "ㅊ" | "ㅌ" => Some("- t"),
        "ㅂ" | "ㅍ" | "ㅄ" | "ㄼ" | "ㄿ" => Some("- p"),
        "ㄵ" => Some("- ch"),
        _ => None,
    }
}

fn aspirated_initial_by_final_h(next_initial: char) -> Option<&'static str> {
    match next_initial {
        'ㄱ' => Some("- k"),
        'ㄷ' => Some("- t"),
        'ㅈ' => Some("- ch"),
        'ㅅ' => Some("- ss"),
        _ => None,
    }
}

fn final_before_following_h(final_: &'static str) -> &'static str {
    match final_ {
        "ㄺ" | "ㄼ" | "ㄿ" => "L",
        "ㄵ" => "N",
        _ if is_stop_final(final_) => "",
        _ => final_alias(final_),
    }
}

fn tensed_initial(initial: char) -> Option<&'static str> {
    match initial {
        'ㄱ' => Some("- kk"),
        'ㄷ' => Some("- tt"),
        'ㅂ' => Some("- pp"),
        'ㅅ' => Some("- ss"),
        'ㅈ' => Some("- jj"),
        _ => None,
    }
}

fn final_alias_without_h(final_: &'static str) -> &'static str {
    match final_ {
        "ㄶ" => "N",
        "ㅀ" => "L",
        "ㅎ" => "",
        _ => final_alias(final_),
    }
}

fn is_stop_final(final_: &str) -> bool {
    is_velar_stop_final(final_) || is_coronal_stop_final(final_) || is_bilabial_stop_final(final_)
}

fn is_tensing_final(final_: &str) -> bool {
    is_stop_final(final_) || matches!(final_, "ㄵ" | "ㄻ")
}

fn is_velar_stop_final(final_: &str) -> bool {
    matches!(final_, "ㄱ" | "ㄲ" | "ㅋ" | "ㄳ" | "ㄺ")
}

fn is_coronal_stop_final(final_: &str) -> bool {
    matches!(final_, "ㄷ" | "ㅅ" | "ㅆ" | "ㅈ" | "ㅊ" | "ㅌ" | "ㅎ")
}

fn is_bilabial_stop_final(final_: &str) -> bool {
    matches!(final_, "ㅂ" | "ㅍ" | "ㅄ" | "ㄼ" | "ㄿ")
}

fn is_n_final(final_: &str) -> bool {
    matches!(final_, "ㄴ" | "ㄵ" | "ㄶ")
}

fn is_liquid_final(final_: &str) -> bool {
    matches!(final_, "ㄹ" | "ㄼ" | "ㄽ" | "ㄾ" | "ㄿ" | "ㅀ")
}

fn is_h_final(final_: &str) -> bool {
    matches!(final_, "ㅎ" | "ㄶ" | "ㅀ")
}

fn is_rieul_to_nieun_environment(final_: &str) -> bool {
    is_velar_stop_final(final_) || is_bilabial_stop_final(final_) || matches!(final_, "ㅁ" | "ㄻ" | "ㅇ")
}

/// `GetNoteText`: the phonetic hint when set, else the lyric; extender notes have no text.
fn note_text(note: &Note) -> String {
    let text = match note.phonetic_hint.as_deref() {
        Some(hint) if !hint.trim().is_empty() => hint,
        _ => note.lyric.as_str(),
    };
    let text = text.trim();
    if text.starts_with('+') {
        String::new()
    } else {
        text.to_string()
    }
}

fn last_hangul(notes: [Option<&Note>; 2]) -> Option<HangulSyllable> {
    notes.into_iter().flatten().find_map(|note| decompose_hangul(&note_text(note)).last().copied())
}

fn first_hangul(notes: [Option<&Note>; 2]) -> Option<HangulSyllable> {
    notes.into_iter().flatten().find_map(|note| decompose_hangul(&note_text(note)).first().copied())
}

type Overrides = HashMap<String, Vec<String>>;

struct DictionaryCache {
    path: PathBuf,
    write_time: Option<SystemTime>,
    entries: Arc<Overrides>,
}

static DICTIONARY_CACHE: Mutex<Option<DictionaryCache>> = Mutex::new(None);

fn ensure_pronunciation_dictionary(path: &Path) -> anyhow::Result<()> {
    if path.is_file() {
        return Ok(());
    }
    if let Some(directory) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(directory)?;
    }
    std::fs::write(path, DEFAULT_PRONUNCIATION_DICTIONARY_TEXT)?;
    Ok(())
}

fn parse_pronunciation_dictionary(path: &Path) -> anyhow::Result<Overrides> {
    let mut result = Overrides::new();
    if !path.is_file() {
        return Ok(result);
    }
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    for raw_line in text.split("\r\n").flat_map(|l| l.split(['\r', '\n'])) {
        let line = strip_inline_comment(raw_line).trim();
        if line.is_empty() || line == "entries:" || line.ends_with(':') {
            continue;
        }
        let Some(colon_index) = line.find(':').filter(|i| *i > 0) else {
            continue;
        };
        let key = unquote(line[..colon_index].trim());
        let value = unquote(line[colon_index + 1..].trim());
        let tokens = tokenize_dictionary_value(value);
        if !key.is_empty() && !tokens.is_empty() {
            result.insert(key.to_string(), tokens);
        }
    }
    Ok(result)
}

fn strip_inline_comment(line: &str) -> &str {
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    for (i, c) in line.char_indices() {
        match c {
            '\'' if !in_double_quote => in_single_quote = !in_single_quote,
            '"' if !in_single_quote => in_double_quote = !in_double_quote,
            '#' if !in_single_quote && !in_double_quote => return &line[..i],
            _ => {}
        }
    }
    line
}

fn unquote(text: &str) -> &str {
    let mut chars = text.chars();
    if let (Some(first), Some(last)) = (chars.next(), chars.next_back()) {
        if (first == '"' && last == '"') || (first == '\'' && last == '\'') {
            return chars.as_str().trim();
        }
    }
    text
}

fn tokenize_dictionary_value(value: &str) -> Vec<String> {
    value.replace(['[', ']', ','], " ").split_whitespace().map(String::from).collect()
}

fn is_dictionary_initial(token: &str) -> bool {
    matches!(
        token,
        "g" | "kk" | "n" | "d" | "tt" | "r" | "m" | "b" | "pp" | "s" | "ss" | "j" | "jj" | "ch" | "k" | "t" | "p" | "h"
            | "y" | "w"
    )
}

fn is_dictionary_vowel(token: &str) -> bool {
    matches!(
        token,
        "a" | "eo" | "o" | "u" | "eu" | "i" | "e" | "ya" | "yeo" | "yo" | "yu" | "yae" | "ye" | "wa" | "we" | "wo" | "wi"
            | "ui"
    )
}

fn is_dictionary_final(token: &str) -> bool {
    matches!(token, "K" | "N" | "T" | "L" | "M" | "P" | "NG")
}

fn build_syllables_from_dictionary_tokens(tokens: &[String]) -> Vec<PronouncedSyllable> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let mut initial = String::new();
        if is_dictionary_initial(&tokens[i]) {
            initial = format!("- {}", tokens[i]);
            i += 1;
        }

        let medial = if i < tokens.len() && is_dictionary_vowel(&tokens[i]) {
            i += 1;
            format!("- {}", tokens[i - 1])
        } else if !initial.is_empty() {
            result.push(PronouncedSyllable { initial, ..Default::default() });
            continue;
        } else {
            i += 1;
            continue;
        };

        let mut final_ = String::new();
        if i < tokens.len() && is_dictionary_final(&tokens[i]) {
            final_ = tokens[i].to_uppercase();
            i += 1;
        }
        result.push(PronouncedSyllable { initial, medial, final_ });
    }
    result
}

fn dictionary_syllable(key: &str, syllable_index: usize, overrides: &Overrides) -> Option<PronouncedSyllable> {
    let tokens = overrides.get(key)?;
    build_syllables_from_dictionary_tokens(tokens).into_iter().nth(syllable_index)
}

fn alias_candidates(alias: &str, starting_alias: bool) -> [String; 2] {
    if starting_alias {
        [format!("- {alias}"), alias.to_string()]
    } else {
        [alias.to_string(), format!("- {alias}")]
    }
}

fn diphthong_lead_duration(syllable_duration: i32) -> i32 {
    (syllable_duration / 6).clamp(12, 35)
}

#[derive(Default)]
pub struct KoreanCPlusV {
    singer: Option<SingerRef>,
}

pub type KoreanCPlusVPhonemizer = KoreanPhonemizer<KoreanCPlusV>;

impl KoreanCPlusV {
    fn convert_phonemes(
        &self,
        notes: &[Note],
        prev: Option<&Note>,
        next: Option<&Note>,
        prev_neighbour: Option<&Note>,
        next_neighbour: Option<&Note>,
    ) -> anyhow::Result<PhonemizerResult> {
        let Some(note) = notes.first() else {
            return Ok(PhonemizerResult::default());
        };
        let lyric = note.lyric.trim();
        let total_duration: i32 = notes.iter().map(|n| n.duration).sum();

        if lyric.starts_with('+') {
            return Ok(PhonemizerResult::default());
        }

        if let Some(syllables) = self.pronunciation_override(lyric, prev_neighbour, next_neighbour)? {
            return Ok(self.build_pronounced_result(&syllables, note, total_duration));
        }

        let decomposed = decompose_hangul(lyric);
        if decomposed.is_empty() {
            let mut phoneme = Phoneme::new(self.resolve_mapped_alias(lyric, note, 0), 0);
            phoneme.index = Some(0);
            return Ok(PhonemizerResult { phonemes: vec![phoneme] });
        }

        let prev_context = last_hangul([prev_neighbour, prev]);
        let next_context = first_hangul([next_neighbour, next]);
        let pronounced = apply_pronunciation_rules(&decomposed, prev_context, next_context);
        Ok(self.build_pronounced_result(&pronounced, note, total_duration))
    }

    fn build_pronounced_result(&self, pronounced: &[PronouncedSyllable], note: &Note, total_duration: i32) -> PhonemizerResult {
        let mut raw: Vec<(String, i32)> = Vec::new();
        let count = pronounced.len() as i32;
        for (i, syllable) in pronounced.iter().enumerate() {
            let i = i as i32;
            let start = total_duration * i / count;
            let end = total_duration * (i + 1) / count;
            let duration = (end - start).max(1);
            let offset = raw.len() as i32;
            let phonemes = self.process_syllable(syllable, duration, start, note, offset);
            raw.extend(phonemes);
        }
        let phonemes = raw
            .into_iter()
            .enumerate()
            .map(|(i, (phoneme, position))| {
                let mut mapped = Phoneme::new(self.resolve_mapped_alias(&phoneme, note, i as i32), position);
                mapped.index = Some(i as i32);
                mapped
            })
            .collect();
        PhonemizerResult { phonemes }
    }

    fn process_syllable(
        &self,
        syllable: &PronouncedSyllable,
        syllable_duration: i32,
        syllable_offset: i32,
        note: &Note,
        phoneme_index_offset: i32,
    ) -> Vec<(String, i32)> {
        let mut phonemes = Vec::new();
        let consonant_duration = if matches!(syllable.initial.as_str(), "- n" | "- r" | "- m") { 20 } else { 25 };

        if !syllable.initial.is_empty() && syllable.initial != "-" {
            phonemes.push((syllable.initial.clone(), syllable_offset));
            if !syllable.medial.is_empty() {
                let vowel_position = syllable_offset + consonant_duration.min((syllable_duration - 1).max(0));
                self.add_medial_phonemes(
                    &mut phonemes,
                    &syllable.medial,
                    vowel_position,
                    syllable_duration,
                    note,
                    phoneme_index_offset,
                    false,
                );
            }
        } else if !syllable.medial.is_empty() {
            self.add_medial_phonemes(
                &mut phonemes,
                &syllable.medial,
                syllable_offset,
                syllable_duration,
                note,
                phoneme_index_offset,
                true,
            );
        }

        if !syllable.final_.is_empty() {
            let final_phoneme = final_alias(&syllable.final_);
            let final_duration = match final_phoneme {
                "M" | "L" | "NG" => 20,
                "N" => 13,
                _ => 40,
            };
            let final_position = syllable_offset + (syllable_duration - final_duration).max(0);
            phonemes.push((final_phoneme.to_string(), final_position));
        }
        phonemes
    }

    #[allow(clippy::too_many_arguments)]
    fn add_medial_phonemes(
        &self,
        phonemes: &mut Vec<(String, i32)>,
        medial: &str,
        position: i32,
        syllable_duration: i32,
        note: &Note,
        phoneme_index_offset: i32,
        starting_alias: bool,
    ) {
        let vowel = medial.strip_prefix("- ").unwrap_or(medial);
        let Some((semivowel, short_vowel, main_vowel)) = diphthong_fallback(vowel) else {
            phonemes.push((if starting_alias { medial } else { vowel }.to_string(), position));
            return;
        };

        let phoneme_index = phoneme_index_offset + phonemes.len() as i32;
        let [full_first, full_second] = alias_candidates(vowel, starting_alias);
        if self.singer.is_none() {
            phonemes.push((full_first, position));
            return;
        }
        if let Some(alias) = self.pick_mapped_alias(&[full_first.clone(), full_second], note, phoneme_index) {
            phonemes.push((alias, position));
            return;
        }

        let second_position = position + diphthong_lead_duration(syllable_duration).min((syllable_duration - 1).max(0));
        if let Some(semivowel) = semivowel {
            if let Some(semivowel_alias) =
                self.pick_mapped_alias(&alias_candidates(semivowel, starting_alias), note, phoneme_index)
            {
                if let Some(main_alias) =
                    self.pick_mapped_alias(&alias_candidates(main_vowel, false), note, phoneme_index + 1)
                {
                    phonemes.push((semivowel_alias, position));
                    phonemes.push((main_alias, second_position));
                    return;
                }
            }
        }

        if let Some(short_alias) = self.pick_mapped_alias(&alias_candidates(short_vowel, starting_alias), note, phoneme_index) {
            if let Some(main_alias) = self.pick_mapped_alias(&alias_candidates(main_vowel, false), note, phoneme_index + 1) {
                phonemes.push((short_alias, position));
                phonemes.push((main_alias, second_position));
                return;
            }
        }

        phonemes.push((full_first, position));
    }

    fn pick_mapped_alias(&self, candidates: &[String], note: &Note, phoneme_index: i32) -> Option<String> {
        candidates.iter().find(|c| self.mapped_alias(c, note, phoneme_index).is_some()).cloned()
    }

    /// `ResolveMappedAlias`'s lookup order, also used by `HasMappedAlias`: the alternate and the voice
    /// color at the shifted tone, then at the note tone, then without the voice color.
    fn mapped_alias(&self, phoneme: &str, note: &Note, phoneme_index: i32) -> Option<String> {
        let singer = self.singer.as_ref()?;
        let attr = attr_at(note, phoneme_index);
        let alt = alt_suffix(attr.alternate);
        let color = attr.voice_color.clone().unwrap_or_default();
        let shifted_tone = note.tone + attr.tone_shift.unwrap_or(0);
        let with_alt = format!("{phoneme}{alt}");

        let found = mapped_oto(singer, &with_alt, shifted_tone, &color)
            .or_else(|| mapped_oto(singer, phoneme, shifted_tone, &color))
            .or_else(|| {
                (attr.tone_shift != Some(0)).then(|| {
                    mapped_oto(singer, &with_alt, note.tone, &color).or_else(|| mapped_oto(singer, phoneme, note.tone, &color))
                })?
            })
            .or_else(|| singer.try_get_mapped_oto(&with_alt, shifted_tone, None))
            .or_else(|| singer.try_get_mapped_oto(phoneme, shifted_tone, None));
        found.map(|oto| oto.alias.clone())
    }

    fn resolve_mapped_alias(&self, phoneme: &str, note: &Note, phoneme_index: i32) -> String {
        if phoneme.trim().is_empty() {
            return phoneme.to_string();
        }
        self.mapped_alias(phoneme, note, phoneme_index).unwrap_or_else(|| phoneme.to_string())
    }

    fn pronunciation_override(
        &self,
        lyric: &str,
        prev_neighbour: Option<&Note>,
        next_neighbour: Option<&Note>,
    ) -> anyhow::Result<Option<Vec<PronouncedSyllable>>> {
        if lyric.trim().is_empty() {
            return Ok(None);
        }
        let overrides = self.load_pronunciation_overrides()?;
        let Some(tokens) = overrides.get(lyric) else {
            return Ok(contextual_pronunciation_override(lyric, prev_neighbour, next_neighbour, &overrides));
        };
        let syllables = build_syllables_from_dictionary_tokens(tokens);
        Ok((!syllables.is_empty()).then_some(syllables))
    }

    fn pronunciation_dictionary_path(&self) -> Option<PathBuf> {
        let singer = self.singer.as_ref()?;
        let location = singer.location();
        if !singer.found() || !singer.loaded() || location.trim().is_empty() {
            return None;
        }
        Some(Path::new(&location).join(PRONUNCIATION_DICTIONARY_FILE_NAME))
    }

    fn load_pronunciation_overrides(&self) -> anyhow::Result<Arc<Overrides>> {
        let Some(path) = self.pronunciation_dictionary_path() else {
            return Ok(Arc::default());
        };
        let mut cache = DICTIONARY_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        ensure_pronunciation_dictionary(&path)?;
        let write_time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(cached) = cache.as_ref().filter(|c| c.path == path && c.write_time == write_time) {
            return Ok(cached.entries.clone());
        }
        let entries = Arc::new(parse_pronunciation_dictionary(&path)?);
        *cache = Some(DictionaryCache { path, write_time, entries: entries.clone() });
        Ok(entries)
    }
}

/// `TryGetContextualPronunciationOverride`: a one-syllable lyric read out of an entry spelled with its
/// neighbours, trying previous + current + next, then previous + current, then current + next.
fn contextual_pronunciation_override(
    lyric: &str,
    prev_neighbour: Option<&Note>,
    next_neighbour: Option<&Note>,
    overrides: &Overrides,
) -> Option<Vec<PronouncedSyllable>> {
    if decompose_hangul(lyric).len() != 1 {
        return None;
    }
    let prev_text = prev_neighbour.map(note_text).unwrap_or_default();
    let next_text = next_neighbour.map(note_text).unwrap_or_default();
    let prev_single = decompose_hangul(&prev_text).len() == 1;
    let next_single = decompose_hangul(&next_text).len() == 1;

    let syllable = (prev_single && next_single)
        .then(|| dictionary_syllable(&format!("{prev_text}{lyric}{next_text}"), 1, overrides))
        .flatten()
        .or_else(|| prev_single.then(|| dictionary_syllable(&format!("{prev_text}{lyric}"), 1, overrides)).flatten())
        .or_else(|| next_single.then(|| dictionary_syllable(&format!("{lyric}{next_text}"), 0, overrides)).flatten())?;
    Some(vec![syllable])
}

impl KoreanProcess for KoreanCPlusV {
    const ROMANIZES_LYRICS: bool = false;

    fn set_singer(&mut self, singer: Option<SingerRef>) {
        self.singer = singer;
    }

    /// `BaseKoreanPhonemizer.Process`; `GenerateEndSound` is `ConvertPhonemes` here, so non-Hangul
    /// lyrics take the same path.
    fn process(&mut self, input: &mut KoreanInput, ctx: &PhonemizerContext) -> anyhow::Result<PhonemizerResult> {
        if input.note().phonetic_hint.is_some() {
            let singer = require_singer(&self.singer)?;
            if let Some(result) = render_phonetic_hint(singer, input.note(), input.total_duration(), ctx) {
                return Ok(result);
            }
        }

        let prev = input.prev.as_deref().cloned();
        let next = input.next.as_deref().cloned();
        let prev_neighbour = input.prev_neighbour.as_deref().cloned();
        let next_neighbour = input.next_neighbour.as_deref().cloned();
        if let Some(conversion) = convert_romaji_note_to_hangeul(&input.notes, prev_neighbour.as_ref(), next_neighbour.as_ref())? {
            input.converted_lyric = Some(conversion.notes[0].lyric.clone());
            let with_lyric = |note: Option<Note>, lyric: Option<Option<String>>| {
                note.map(|n| Note { lyric: lyric.flatten().unwrap_or_default(), ..n })
            };
            let prev_neighbour = with_lyric(prev_neighbour, conversion.prev_lyric);
            let next_neighbour = with_lyric(next_neighbour, conversion.next_lyric);
            return self.convert_phonemes(
                &conversion.notes,
                prev.as_ref(),
                next.as_ref(),
                prev_neighbour.as_ref(),
                next_neighbour.as_ref(),
            );
        }
        self.convert_phonemes(&input.notes, prev.as_ref(), next.as_ref(), prev_neighbour.as_ref(), next_neighbour.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openutau_core::api::Phonemizer;

    use super::*;
    use crate::builtin::builtin_factories;
    use crate::test_support::TestSinger;

    fn notes(lyrics: &[&str]) -> Vec<Note> {
        lyrics
            .iter()
            .enumerate()
            .map(|(i, lyric)| Note {
                lyric: lyric.to_string(),
                tone: 60,
                position: 480 * (i as i32 + 1),
                duration: 480,
                ..Default::default()
            })
            .collect()
    }

    fn run(singer: Option<SingerRef>, lyrics: &[&str]) -> Vec<Vec<(String, i32)>> {
        let notes = notes(lyrics);
        let ctx = PhonemizerContext::default();
        let mut phonemizer = KoreanCPlusVPhonemizer::default();
        phonemizer.set_singer(singer).unwrap();
        let groups: Vec<Vec<Note>> = notes.iter().map(|n| vec![n.clone()]).collect();
        phonemizer.set_up(&groups, &ctx).unwrap();
        (0..notes.len())
            .map(|i| {
                let prev = i.checked_sub(1).map(|p| &notes[p]);
                let next = notes.get(i + 1);
                let result = phonemizer.process(&notes[i..=i], prev, next, prev, next, &[], &ctx).unwrap();
                result.phonemes.into_iter().map(|p| (p.phoneme, p.position)).collect()
            })
            .collect()
    }

    fn aliases(singer: Option<SingerRef>, lyrics: &[&str]) -> Vec<Vec<String>> {
        run(singer, lyrics).into_iter().map(|ps| ps.into_iter().map(|(p, _)| p).collect()).collect()
    }

    fn owned(expected: &[&[&str]]) -> Vec<Vec<String>> {
        expected.iter().map(|ps| ps.iter().map(|p| p.to_string()).collect()).collect()
    }

    #[test]
    fn registered_with_csharp_attributes() {
        let factory = builtin_factories()
            .into_iter()
            .find(|f| f.id == "OpenUtau.Plugin.KoreanCplusV.KoreanCVPhonemizer")
            .expect("KO C+V registered");
        assert_eq!(
            (factory.name.as_str(), factory.tag.as_str(), factory.author.as_str(), factory.language.as_str()),
            ("Korean C+V Phonemizer", "KO C+V", "SODAsoo", "KO")
        );
    }

    #[test]
    fn splits_syllables_of_one_note_with_csharp_timing() {
        assert_eq!(
            run(None, &["국물"]),
            vec![vec![
                ("- g".to_string(), 0),
                ("u".into(), 25),
                ("NG".into(), 220),
                ("- m".into(), 240),
                ("u".into(), 260),
                ("L".into(), 460),
            ]]
        );
    }

    #[test]
    fn applies_pronunciation_rules_across_notes() {
        let cases: &[(&[&str], &[&[&str]])] = &[
            (&["음", "악"], &[&["- eu"], &["- m", "a", "K"]]),
            (&["좋", "다"], &[&["- j", "o"], &["- t", "a"]]),
            (&["학", "교"], &[&["- h", "a", "K"], &["- kk", "yo"]]),
            (&["같", "이"], &[&["- g", "a"], &["- ch", "i"]]),
            (&["신", "라"], &[&["- s", "i", "L"], &["- r", "a"]]),
            (&["입", "니", "다"], &[&["- i", "M"], &["- n", "i"], &["- d", "a"]]),
            (&["많", "고"], &[&["- m", "a", "N"], &["- k", "o"]]),
            (&["의"], &[&["- ui"]]),
            (&["R"], &[&["R"]]),
            (&["ga"], &[&["- g", "a"]]),
        ];
        for (lyrics, expected) in cases {
            assert_eq!(aliases(None, lyrics), owned(expected), "{lyrics:?}");
        }
    }

    #[test]
    fn neighbour_phonetic_hint_is_the_context() {
        let mut notes = notes(&["x", "물"]);
        notes[0].phonetic_hint = Some("국".into());
        let mut phonemizer = KoreanCPlusVPhonemizer::default();
        phonemizer.set_singer(None).unwrap();
        let ctx = PhonemizerContext::default();
        let result = phonemizer.process(&notes[1..], Some(&notes[0]), None, Some(&notes[0]), None, &[], &ctx).unwrap();
        let phonemes: Vec<String> = result.phonemes.into_iter().map(|p| p.phoneme).collect();
        assert_eq!(phonemes, ["- m", "u", "L"]);
    }

    #[test]
    fn diphthongs_fall_back_to_semivowel_or_short_vowel() {
        let semivowel = TestSinger::temp("ko-cplusv-semivowel", &["- y", "a", "- eu", "i"]);
        assert_eq!(run(Some(semivowel.clone()), &["야"]), vec![vec![("- y".to_string(), 0), ("a".into(), 35)]]);
        assert_eq!(aliases(Some(semivowel), &["의"]), owned(&[&["- eu", "i"]]));

        let short_vowel = TestSinger::temp("ko-cplusv-short-vowel", &["- i", "a", "- n"]);
        assert_eq!(aliases(Some(short_vowel), &["야", "냐"]), owned(&[&["- i", "a"], &["- n", "- i", "a"]]));

        let full = TestSinger::temp("ko-cplusv-full", &["ya", "- y", "a"]);
        assert_eq!(aliases(Some(full), &["야"]), owned(&[&["ya"]]));

        let none = TestSinger::temp("ko-cplusv-none", &["a"]);
        assert_eq!(aliases(Some(none), &["야"]), owned(&[&["- ya"]]));
    }

    #[test]
    fn creates_dictionary_in_singer_folder_and_uses_overrides() {
        let singer = TestSinger::temp("ko-cplusv-dictionary", &["- kk", "o", "T"]);
        let path = Path::new(&singer.location()).join(PRONUNCIATION_DICTIONARY_FILE_NAME);
        assert!(!path.exists());

        assert_eq!(aliases(Some(singer.clone()), &["꽃잎"]), owned(&[&["- kk", "o", "T", "- n", "i", "P"]]));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_PRONUNCIATION_DICTIONARY_TEXT);

        assert_eq!(aliases(Some(singer), &["꽃", "잎", "이"]), owned(&[&["- kk", "o", "T"], &["- n", "i"], &["- p", "i"]]));
    }

    #[test]
    fn rereads_dictionary_when_write_time_changes() {
        let singer = TestSinger::temp("ko-cplusv-reload", &[]);
        let path = Path::new(&singer.location()).join(PRONUNCIATION_DICTIONARY_FILE_NAME);
        assert_eq!(aliases(Some(singer.clone()), &["가"]), owned(&[&["- g", "a"]]));

        let rewrite = |text: &str, seconds: u64| {
            std::fs::write(&path, text).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() + Duration::from_secs(seconds)).unwrap();
        };
        rewrite("entries:\n  가: \"d a K\" # comment\n", 10);
        assert_eq!(aliases(Some(singer.clone()), &["가"]), owned(&[&["- d", "a", "K"]]));

        rewrite("\u{feff}entries:\r\n  '가': [n, a]\r\n", 20);
        assert_eq!(aliases(Some(singer), &["가"]), owned(&[&["- n", "a"]]));
    }

    #[test]
    fn dictionary_tokens_build_syllables_like_csharp() {
        let tokens: Vec<String> = "kk o T n i p i x g".split(' ').map(String::from).collect();
        let syllables = build_syllables_from_dictionary_tokens(&tokens);
        let rendered: Vec<(&str, &str, &str)> =
            syllables.iter().map(|s| (s.initial.as_str(), s.medial.as_str(), s.final_.as_str())).collect();
        assert_eq!(rendered, [("- kk", "- o", "T"), ("- n", "- i", ""), ("- p", "- i", ""), ("- g", "", "")]);
    }
}
