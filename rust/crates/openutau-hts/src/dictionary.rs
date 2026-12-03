//! The phoneme dictionary of the HTS label renderers and phonemizers (`LoadDict`, `LoadTable`,
//! `LoadConf`, `LoadG2p` and `GetPhonemeType` of C# `HTSLabelRenderer`): a .table of lyrics and
//! phonemes, and a .conf of phoneme classes.

use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use openutau_phonemizers::g2p::{G2pDictionary, G2pFallbacks, G2pRef};

use crate::util::{read_lines, read_text, split_whitespace_keep_empty};

#[derive(Clone, Debug, Default)]
pub struct HtsDictionary {
    pub phone_dict: IndexMap<String, Vec<String>>,
    pub vowels: Vec<String>,
    pub consonants: Vec<String>,
    pub breaks: Vec<String>,
    pub pauses: Vec<String>,
    pub silences: Vec<String>,
    pub macron_lyrics: Vec<String>,
}

fn key_not_found(key: &str) -> anyhow::Error {
    anyhow::anyhow!("The given key '{key}' was not present in the dictionary.")
}

impl HtsDictionary {
    /// A .conf file is read as classes, anything else as a table.
    pub fn load_dict(&mut self, path: &Path, encoding: &'static encoding_rs::Encoding) -> anyhow::Result<()> {
        let text = read_text(path, encoding)?;
        if path.to_string_lossy().ends_with(".conf") {
            self.load_conf(&text);
        } else {
            self.load_table(&text);
        }
        Ok(())
    }

    /// Each line is a lyric followed by its phonemes.
    pub fn load_table(&mut self, text: &str) {
        for line in read_lines(text) {
            let parts = split_whitespace_keep_empty(line);
            self.phone_dict.insert(parts[0].to_string(), parts[1..].iter().map(|s| s.to_string()).collect());
        }
    }

    /// `KEY="a,b"` lines, after the default silence, pause and break.
    pub fn load_conf(&mut self, text: &str) {
        self.phone_dict.insert("SILENCES".into(), vec!["sil".into()]);
        self.phone_dict.insert("PAUSES".into(), vec!["pau".into()]);
        self.phone_dict.insert("BREAK".into(), vec!["br".into()]);
        for line in read_lines(text) {
            if !line.contains('=') {
                continue;
            }
            let mut parts = line.split('=');
            let key = parts.next().unwrap_or_default();
            let value = parts.next().unwrap_or_default();
            self.phone_dict.insert(key.to_string(), value.trim_matches('"').split(',').map(String::from).collect());
        }
    }

    /// `Dictionary.Add`: fails when the key exists.
    pub fn add(&mut self, key: &str, phonemes: &[&str]) -> anyhow::Result<()> {
        anyhow::ensure!(!self.phone_dict.contains_key(key), "An item with the same key has already been added. Key: {key}");
        self.phone_dict.insert(key.to_string(), phonemes.iter().map(|s| s.to_string()).collect());
        Ok(())
    }

    fn get(&self, key: &str) -> anyhow::Result<&Vec<String>> {
        self.phone_dict.get(key).ok_or_else(|| key_not_found(key))
    }

    /// `LoadG2p`: phonemes outside the classes are consonants; everything that is not a
    /// consonant is a vowel symbol. Each lyric also gets its vowel-reduced and macron entries.
    pub fn build_g2p(&mut self) -> anyhow::Result<G2pRef> {
        let mut builder = G2pDictionary::builder();
        let vowels = self.get("VOWELS")?.clone();
        let breaks = self.get("BREAK")?.clone();
        let pauses = self.get("PAUSES")?.clone();
        let silences = self.get("SILENCES")?.clone();
        let consonants = self.get("PHONEME_CL")?.clone();
        let macrons = self.get("MACRON")?.clone();
        self.vowels.extend(vowels);
        self.breaks.extend(breaks);
        self.pauses.extend(pauses);
        self.silences.extend(silences);
        self.consonants.extend(consonants);
        self.macron_lyrics.extend(macrons.iter().cloned());
        for phonemes in self.phone_dict.values() {
            for phoneme in phonemes {
                let classified = self.consonants.contains(phoneme)
                    || self.vowels.contains(phoneme)
                    || self.breaks.contains(phoneme)
                    || self.pauses.contains(phoneme)
                    || self.silences.contains(phoneme);
                if !classified {
                    self.consonants.push(phoneme.clone());
                }
                builder.add_symbol(phoneme, !self.consonants.contains(phoneme));
            }
        }
        let reductions = self.get("VOWEL_REDUCTION")?.clone();
        for (entry, phonemes) in &self.phone_dict {
            builder.add_entry(entry, phonemes);
            for reduction in &reductions {
                let mut reduced: Vec<&String> = Vec::new();
                for phoneme in phonemes.iter().filter(|p| !self.vowels.contains(p)) {
                    if !reduced.contains(&phoneme) {
                        reduced.push(phoneme);
                    }
                }
                if reduced.is_empty() {
                    continue;
                }
                builder.add_entry(&format!("{entry}{reduction}"), reduced);
            }
            for macron in &macrons {
                let added: Vec<&String> = phonemes.iter().filter(|p| self.vowels.contains(p)).collect();
                if added.is_empty() {
                    continue;
                }
                builder.add_entry(&format!("{entry}{macron}"), phonemes.iter().chain(added));
                self.macron_lyrics.push(format!("{entry}{macron}"));
            }
        }
        Ok(Arc::new(G2pFallbacks::new(vec![Arc::new(builder.build())])))
    }

    /// `GetPhonemeType`: v, p, s, b, or c for everything else.
    pub fn phoneme_type(&self, phoneme: &str) -> &'static str {
        let has = |list: &[String]| list.iter().any(|p| p == phoneme);
        if phoneme == "xx" {
            "xx"
        } else if has(&self.vowels) {
            "v"
        } else if has(&self.pauses) {
            "p"
        } else if has(&self.silences) {
            "s"
        } else if has(&self.breaks) {
            "b"
        } else {
            "c"
        }
    }

    pub fn is_pause_like(&self, symbol: &str) -> bool {
        let has = |list: &[String]| list.iter().any(|p| p == symbol);
        has(&self.pauses) || has(&self.silences) || has(&self.breaks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "VOWELS=\"a,i,u,e,o,N\"\nPHONEME_CL=\"cl\"\nVOWEL_REDUCTION=\"'\"\nMACRON=\"ー\"\n";
    const TABLE: &str = "か k a\nあ a\nっ cl\n";

    fn dictionary() -> HtsDictionary {
        let mut dictionary = HtsDictionary::default();
        dictionary.load_conf(CONF);
        dictionary.load_table(TABLE);
        dictionary
    }

    #[test]
    fn conf_lines_are_classes_after_the_defaults() {
        let dictionary = dictionary();

        assert_eq!(dictionary.phone_dict["VOWELS"], vec!["a", "i", "u", "e", "o", "N"]);
        assert_eq!(dictionary.phone_dict["PAUSES"], vec!["pau"]);
        assert_eq!(dictionary.phone_dict["か"], vec!["k", "a"]);
    }

    #[test]
    fn g2p_adds_reduced_and_macron_entries() {
        let mut dictionary = dictionary();

        let g2p = dictionary.build_g2p().unwrap();

        assert_eq!(g2p.query("か'"), Some(vec!["k".to_string()]));
        assert_eq!(g2p.query("かー"), Some(vec!["k".to_string(), "a".into(), "a".into()]));
        assert!(g2p.query("あ'").is_none());
        assert!(g2p.is_vowel("a") && g2p.is_vowel("pau") && !g2p.is_vowel("k") && !g2p.is_vowel("cl"));
        assert!(dictionary.macron_lyrics.contains(&"かー".to_string()));
        assert_eq!(dictionary.phoneme_type("pau"), "p");
        assert_eq!(dictionary.phoneme_type("cl"), "c");
        assert_eq!(dictionary.phoneme_type("xx"), "xx");
    }

    #[test]
    fn missing_classes_fail_and_duplicate_adds_fail() {
        let mut dictionary = HtsDictionary::default();
        dictionary.load_table(TABLE);

        assert!(dictionary.build_g2p().is_err());
        assert!(dictionary.add("か", &["pau"]).is_err());
        assert!(dictionary.add("R", &["pau"]).is_ok());
    }
}
