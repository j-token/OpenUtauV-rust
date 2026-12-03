//! C# `CoeiroinkConfig`: the speaker's metas.json and each style model's config.yaml.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use regex::Regex;

pub const EXPORTER_URL: &str = "https://github.com/emeraldsingers/coeiroink-onnx-exporter";
pub const METAS_FILE: &str = "metas.json";
pub const DURATION_MODEL_FILE: &str = "duration.onnx";
pub const SYNTH_MODEL_FILE: &str = "synth.onnx";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoeiroinkStyle {
    pub name: String,
    pub id: i32,
    pub model_dir: PathBuf,
    pub icon: PathBuf,
}

impl CoeiroinkStyle {
    pub fn duration_model_path(&self) -> PathBuf {
        self.model_dir.join(DURATION_MODEL_FILE)
    }

    pub fn synth_model_path(&self) -> PathBuf {
        self.model_dir.join(SYNTH_MODEL_FILE)
    }

    pub fn config_path(&self) -> PathBuf {
        self.model_dir.join("config.yaml")
    }

    pub fn is_exported(&self) -> bool {
        self.duration_model_path().is_file() && self.synth_model_path().is_file()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoeiroinkConfig {
    pub speaker_name: String,
    pub speaker_uuid: String,
    pub version: String,
    pub styles: Vec<CoeiroinkStyle>,
}

/// `IsCoeiroinkFolder`: metas.json with a model folder.
pub fn is_coeiroink_folder(dir: &Path) -> bool {
    dir.join(METAS_FILE).is_file() && dir.join("model").is_dir()
}

fn list_dirs(dir: &Path, deep: bool, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            out.push(path.clone());
            if deep {
                list_dirs(&path, deep, out)?;
            }
        }
    }
    Ok(())
}

fn write_character_files(dir: &Path) -> anyhow::Result<()> {
    let config = CoeiroinkConfig::load(dir)?;
    let newline = if cfg!(windows) { "\r\n" } else { "\n" };
    std::fs::write(dir.join("character.txt"), format!("name={}{newline}", config.speaker_name))?;
    let yaml_file = dir.join("character.yaml");
    if !yaml_file.exists() {
        let bank_config = openutau_classic::VoicebankConfig {
            singer_type: Some(openutau_core::ustx::USingerType::Coeiroink.name().into()),
            text_file_encoding: Some("utf-8".into()),
            default_phonemizer: Some(crate::DEFAULT_PHONEMIZER.into()),
            ..Default::default()
        };
        bank_config.save(&yaml_file)?;
    }
    Ok(())
}

/// `VoicebankLoader.EnsureCoeiroinkCharacterFiles`: COEIROINK folders under `base_path` without a
/// character.txt get one named after the speaker, and a character.yaml selecting COEIROINK.
pub fn ensure_character_files(base_path: &Path, deep: bool) {
    let prepare = || -> anyhow::Result<()> {
        let mut dirs = Vec::new();
        list_dirs(base_path, deep, &mut dirs)?;
        for dir in dirs {
            if dir.join("character.txt").exists() || !is_coeiroink_folder(&dir) {
                continue;
            }
            write_character_files(&dir)?;
        }
        Ok(())
    };
    if let Err(e) = prepare() {
        log::error!("Failed to prepare COEIROINK voicebank files. {e:#}");
    }
}

fn string_property(root: &serde_json::Value, name: &str) -> String {
    root.get(name).and_then(|v| v.as_str()).unwrap_or_default().to_string()
}

impl CoeiroinkConfig {
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(dir.join(METAS_FILE))?;
        Self::parse(text.trim_start_matches('\u{feff}'), dir)
    }

    pub fn parse(text: &str, dir: &Path) -> anyhow::Result<Self> {
        let root: serde_json::Value = serde_json::from_str(text)?;
        let mut config = CoeiroinkConfig {
            speaker_name: string_property(&root, "speakerName"),
            speaker_uuid: string_property(&root, "speakerUuid"),
            version: string_property(&root, "version"),
            styles: Vec::new(),
        };
        if let Some(styles) = root.get("styles") {
            let styles = styles.as_array().ok_or_else(|| anyhow::anyhow!("The requested operation requires an element of type 'Array'."))?;
            for style in styles {
                let id = style
                    .get("styleId")
                    .ok_or_else(|| anyhow::anyhow!("The given key was not present in the dictionary."))?
                    .as_i64()
                    .and_then(|id| i32::try_from(id).ok())
                    .ok_or_else(|| anyhow::anyhow!("The requested operation requires an element of type 'Number'."))?;
                let name = style.get("styleName").ok_or_else(|| anyhow::anyhow!("The given key was not present in the dictionary."))?;
                config.styles.push(CoeiroinkStyle {
                    name: name.as_str().map(String::from).unwrap_or_else(|| id.to_string()),
                    id,
                    model_dir: dir.join("model").join(id.to_string()),
                    icon: dir.join("icons").join(format!("{id}.png")),
                });
            }
        }
        Ok(config)
    }
}

static TOKEN: Lazy<Regex> = Lazy::new(|| Regex::new(r"^-\s*(.+?)\s*$").unwrap());
static SAMPLING_RATE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s+sampling_rate:\s*(\d+)").unwrap());
static HOP_LENGTH: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s+hop_length:\s*(\d+)").unwrap());
static HIDDEN_CHANNELS: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s+hidden_channels:\s*(\d+)").unwrap());

#[derive(Clone, Debug, PartialEq)]
pub struct CoeiroinkModelConfig {
    pub tokens: Vec<String>,
    pub sample_rate: i32,
    pub hop_length: i32,
    pub hidden_channels: i32,
}

impl Default for CoeiroinkModelConfig {
    fn default() -> Self {
        CoeiroinkModelConfig { tokens: Vec::new(), sample_rate: 44100, hop_length: 512, hidden_channels: 192 }
    }
}

fn read_int(line: &str, pattern: &Regex, fallback: i32) -> anyhow::Result<i32> {
    match pattern.captures(line) {
        Some(caps) => caps[1].parse().map_err(|_| anyhow::anyhow!("Value was either too large or too small for an Int32.")),
        None => Ok(fallback),
    }
}

fn unquote(value: &str) -> String {
    let quoted = value.len() >= 2 && (value.starts_with('\'') && value.ends_with('\'') || value.starts_with('"') && value.ends_with('"'));
    if quoted {
        value[1..value.len() - 1].replace("''", "'")
    } else {
        value.to_string()
    }
}

impl CoeiroinkModelConfig {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text, path)
    }

    /// Reads the token list and the audio settings line by line, not as YAML.
    pub fn parse(text: &str, path: &Path) -> anyhow::Result<Self> {
        let mut config = CoeiroinkModelConfig::default();
        let mut in_tokens = false;
        for line in text.trim_start_matches('\u{feff}').lines() {
            if in_tokens {
                if let Some(caps) = TOKEN.captures(line) {
                    config.tokens.push(unquote(&caps[1]));
                    continue;
                }
                in_tokens = false;
            }
            if line.starts_with("token_list:") {
                in_tokens = true;
                continue;
            }
            config.sample_rate = read_int(line, &SAMPLING_RATE, config.sample_rate)?;
            config.hop_length = read_int(line, &HOP_LENGTH, config.hop_length)?;
            config.hidden_channels = read_int(line, &HIDDEN_CHANNELS, config.hidden_channels)?;
        }
        anyhow::ensure!(!config.tokens.is_empty(), "token_list was not found in {}", path.display());
        Ok(config)
    }

    pub fn frame_ms(&self) -> f64 {
        self.hop_length as f64 * 1000.0 / self.sample_rate as f64
    }

    /// The first index of each token.
    pub fn token_ids(&self) -> HashMap<String, i64> {
        let mut map = HashMap::new();
        for (i, token) in self.tokens.iter().enumerate() {
            map.entry(token.clone()).or_insert(i as i64);
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metas_list_styles_with_their_model_folders() {
        let dir = Path::new("speaker");
        let config = CoeiroinkConfig::parse(
            r#"{"speakerName":"つくよみちゃん","speakerUuid":"u-1","version":"1.0.0","styles":[{"styleName":"れいせい","styleId":0},{"styleName":null,"styleId":5}]}"#,
            dir,
        )
        .unwrap();

        assert_eq!((config.speaker_name.as_str(), config.speaker_uuid.as_str(), config.version.as_str()), ("つくよみちゃん", "u-1", "1.0.0"));
        assert_eq!(config.styles[0].name, "れいせい");
        assert_eq!(config.styles[1].name, "5");
        assert_eq!(config.styles[1].model_dir, dir.join("model").join("5"));
        assert_eq!(config.styles[1].icon, dir.join("icons").join("5.png"));
        assert_eq!(config.styles[0].synth_model_path(), dir.join("model").join("0").join("synth.onnx"));
        assert!(CoeiroinkConfig::parse(r#"{"styles":[{"styleName":"a"}]}"#, dir).is_err());
    }

    #[test]
    fn speaker_folders_get_character_files_once() {
        let base = tempfile::tempdir().unwrap();
        let speaker = base.path().join("speaker");
        std::fs::create_dir_all(speaker.join("model")).unwrap();
        std::fs::write(speaker.join(METAS_FILE), r#"{"speakerName":"つくよみちゃん","styles":[]}"#).unwrap();
        std::fs::create_dir_all(base.path().join("other")).unwrap();

        ensure_character_files(base.path(), false);

        let text = std::fs::read_to_string(speaker.join("character.txt")).unwrap();
        assert_eq!(text.trim_end(), "name=つくよみちゃん");
        let yaml = openutau_classic::VoicebankConfig::load(&speaker.join("character.yaml")).unwrap().unwrap();
        assert_eq!(yaml.singer_type.as_deref(), Some("coeiroink"));
        assert_eq!(yaml.text_file_encoding.as_deref(), Some("utf-8"));
        assert_eq!(yaml.default_phonemizer.as_deref(), Some(crate::DEFAULT_PHONEMIZER));
        assert!(!base.path().join("other").join("character.txt").exists());

        std::fs::write(speaker.join("character.txt"), "name=kept").unwrap();
        ensure_character_files(base.path(), false);
        assert_eq!(std::fs::read_to_string(speaker.join("character.txt")).unwrap(), "name=kept");
    }

    #[test]
    fn model_config_reads_tokens_and_audio_settings() {
        let text = "token_list:\n- <blank>\n- '^'\n- \"$\"\n- 'it''s'\n- a\n- a\nencoder_conf:\n    hidden_channels: 256\ntts_conf:\n    sampling_rate: 24000\n    hop_length: 256\n";
        let config = CoeiroinkModelConfig::parse(text, Path::new("config.yaml")).unwrap();

        assert_eq!(config.tokens, vec!["<blank>", "^", "$", "it's", "a", "a"]);
        assert_eq!((config.sample_rate, config.hop_length, config.hidden_channels), (24000, 256, 256));
        assert_eq!(config.frame_ms(), 256.0 * 1000.0 / 24000.0);
        assert_eq!(config.token_ids()["a"], 4);
        assert_eq!(CoeiroinkModelConfig::parse("x: 1\n", Path::new("c.yaml")).unwrap_err().to_string(), "token_list was not found in c.yaml");
    }
}
