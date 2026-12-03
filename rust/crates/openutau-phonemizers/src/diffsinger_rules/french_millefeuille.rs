//! `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerFrenchMillefeuillePhonemizer.cs`: liaison. A
//! word spelled with a final consonant drops its final liaison consonant unless the next word
//! starts with a vowel or the word always sounds it; a trailing "*" inverts the choice.

use openutau_core::api::Note;

use crate::util::to_lower_invariant;

const LIAISON_CONSONANTS: &[&str] = &["s", "z", "t", "d", "n", "ng", "f", "v", "r"];

const MANDATORY_LIAISON_WORDS: &[&str] = &[
    "accessit", "affidavit", "audit", "azimut", "brut", "cajeput", "cet", "chut", "coït", "comput", "déficit", "diktat",
    "dot", "exeat", "exit", "fiat", "granit", "huit", "incipit", "introït", "inuit", "kumquat", "lut", "magnificat",
    "mat", "mazout", "net", "obit", "occiput", "pat", "prétérit", "prurit", "rut", "satisfecit", "scorbut", "sinciput",
    "transat", "transit", "ut", "zut",
];

const CONSONANT_LETTERS: &str = "bcdfghjklmnpqrstvwxyzç";
const VOWEL_LETTERS: &str = "aeiouàâäéèêëîïôöùûüÿœ";

fn without_star(lyric: &str) -> &str {
    let lyric = lyric.trim();
    match lyric.strip_suffix('*') {
        Some(rest) => rest.trim(),
        None => lyric,
    }
}

/// `NormalizeWord`.
fn normalize_word(lyric: &str) -> String {
    to_lower_invariant(without_star(lyric))
}

/// `GetBaseSymbol`: the symbol without its language prefix.
fn base_symbol(symbol: &str) -> &str {
    match symbol.rfind('/') {
        Some(i) if i < symbol.len() - 1 => &symbol[i + 1..],
        _ => symbol,
    }
}

fn first_letter_is_vowel(lyric: &str) -> bool {
    without_star(lyric)
        .chars()
        .next()
        .is_some_and(|c| to_lower_invariant(&c.to_string()).chars().all(|c| VOWEL_LETTERS.contains(c)))
}

/// `PostProcessWordSymbols`: the symbols of `phrase[word_index]` after liaison.
pub fn post_process_word_symbols(phrase: &[Vec<Note>], word_index: usize, symbols: Vec<String>) -> Vec<String> {
    let Some(first_note) = phrase.get(word_index).and_then(|word| word.first()) else {
        return symbols;
    };
    if symbols.is_empty() || first_note.phonetic_hint.as_deref().is_some_and(|hint| !hint.is_empty()) {
        return symbols;
    }
    let raw_lyric = first_note.lyric.as_str();
    let has_star = raw_lyric.ends_with('*');
    let norm = normalize_word(raw_lyric);
    let Some(last_char) = norm.chars().last() else {
        return symbols;
    };
    let spelling_ends_with_consonant = CONSONANT_LETTERS.contains(last_char);
    let last_symbol = base_symbol(symbols.last().expect("symbols are not empty"));
    if !spelling_ends_with_consonant || !LIAISON_CONSONANTS.contains(&last_symbol) {
        return symbols;
    }

    let next_lyric = phrase.get(word_index + 1).and_then(|word| word.first()).map(|n| n.lyric.as_str()).unwrap_or("");
    let mut keep_final = MANDATORY_LIAISON_WORDS.contains(&norm.as_str()) || first_letter_is_vowel(next_lyric);
    if has_star {
        keep_final = !keep_final;
    }
    if keep_final || symbols.len() == 1 {
        return symbols;
    }
    let mut trimmed = symbols;
    trimmed.pop();
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(lyrics: &[&str]) -> Vec<Vec<Note>> {
        lyrics.iter().map(|lyric| vec![Note { lyric: lyric.to_string(), ..Default::default() }]).collect()
    }

    fn post(lyrics: &[&str], index: usize, symbols: &[&str]) -> Vec<String> {
        post_process_word_symbols(&phrase(lyrics), index, symbols.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn a_final_liaison_consonant_is_silent_before_a_consonant_or_at_the_end() {
        assert_eq!(post(&["les", "chats"], 0, &["l", "eh", "z"]), ["l", "eh"]);
        assert_eq!(post(&["petit"], 0, &["p", "ih", "t", "ih", "t"]), ["p", "ih", "t", "ih"]);
        assert_eq!(post(&["les", "chats"], 0, &["fr/l", "fr/eh", "fr/z"]), ["fr/l", "fr/eh"]);
    }

    #[test]
    fn the_next_word_starting_with_a_vowel_keeps_the_liaison() {
        assert_eq!(post(&["les", "amis"], 0, &["l", "eh", "z"]), ["l", "eh", "z"]);
        assert_eq!(post(&["les", " Été* "], 0, &["l", "eh", "z"]), ["l", "eh", "z"]);
        assert_eq!(post(&["les", "œuvres"], 0, &["l", "eh", "z"]), ["l", "eh", "z"]);
    }

    #[test]
    fn mandatory_words_keep_and_a_star_inverts() {
        assert_eq!(post(&["huit", "chats"], 0, &["w", "ih", "t"]), ["w", "ih", "t"]);
        assert_eq!(post(&["Net*"], 0, &["n", "eh", "t"]), ["n", "eh"]);
        assert_eq!(post(&["les*", "chats"], 0, &["l", "eh", "z"]), ["l", "eh", "z"]);
        assert_eq!(post(&["les*", "amis"], 0, &["l", "eh", "z"]), ["l", "eh"]);
    }

    #[test]
    fn other_words_are_kept() {
        assert_eq!(post(&["chat"], 0, &["sh", "ah"]), ["sh", "ah"]);
        assert_eq!(post(&["aime"], 0, &["eh", "m"]), ["eh", "m"]);
        assert_eq!(post(&["est"], 0, &["eh"]), ["eh"]);
        assert_eq!(post(&["s"], 0, &["s"]), ["s"]);
        assert_eq!(post(&["les"], 0, &[]), Vec::<String>::new());
    }

    #[test]
    fn a_phonetic_hint_skips_liaison() {
        let mut phrase = phrase(&["les", "chats"]);
        phrase[0][0].phonetic_hint = Some("l eh z".into());

        let symbols = post_process_word_symbols(&phrase, 0, vec!["l".into(), "eh".into(), "z".into()]);

        assert_eq!(symbols, ["l", "eh", "z"]);
    }
}
