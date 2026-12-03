//! What the UtauV DiffSinger phonemizers add to the base G2p phonemizer: their language
//! definitions and the rules that need no model. The phonemizers run in openutau-diffsinger.

pub mod brapa;
pub mod french_millefeuille;
pub mod refined;
pub mod spanish_plus;

/// `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerThaiPhonemizer.cs`, on `g2p::thai_g2p`.
pub mod thai {
    pub const CLASS_NAME: &str = "DiffSingerThaiPhonemizer";
    pub const DICTIONARY: &str = "dsdict-th.yaml";
    pub const LANG_CODE: &str = "th";
    pub const VOWELS: &[&str] = &["a", "i", "u", "e", "o", "A", "O", "E", "Ua", "U", "ia", "ua", "I", "au"];
    pub const CONSONANTS: &[&str] = &[
        "b", "ch", "d", "f", "h", "j", "k", "kk", "l", "m", "n", "ng", "p", "pp", "r", "s", "t", "tt", "w", "W", "y", "Y",
        "B", "D", "K",
    ];
}

/// `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerRussianHhsktPhonemizer.cs`, on
/// `g2p::russian_hhskt_g2p`.
pub mod russian_hhskt {
    pub const CLASS_NAME: &str = "DiffSingerRussianHhsktPhonemizer";
    pub const DICTIONARY: &str = "dsdict-ru-hhskt.yaml";
    pub const LANG_CODE: &str = "ru";
    pub const VOWELS: &[&str] = &["i", "y", "e", "a", "o", "u", "ax", "x", "ex"];
    pub const CONSONANTS: &[&str] = &[
        "p", "py", "b", "by", "ch", "ts", "t", "ty", "d", "dy", "k", "ky", "g", "gy", "f", "fy", "v", "vy", "s", "sy", "sh",
        "shy", "z", "zy", "zh", "h", "hy", "m", "my", "n", "ny", "l", "ly", "r", "ry", "j",
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::g2p::{brapa_g2p, russian_hhskt_g2p, G2pRef};

    fn assert_types(g2p: &G2pRef, vowels: &[&str], consonants: &[&str]) {
        for vowel in vowels {
            assert!(g2p.is_valid_symbol(vowel) && g2p.is_vowel(vowel), "{vowel}");
        }
        for consonant in consonants.iter().filter(|c| !matches!(**c, "cl" | "vf")) {
            assert!(g2p.is_valid_symbol(consonant) && !g2p.is_vowel(consonant), "{consonant}");
        }
    }

    #[test]
    fn declared_vowels_and_consonants_match_the_pack_symbol_types() {
        assert_types(&russian_hhskt_g2p(), russian_hhskt::VOWELS, russian_hhskt::CONSONANTS);
        assert_types(&brapa_g2p(), brapa::VOWELS, brapa::CONSONANTS);
    }
}
