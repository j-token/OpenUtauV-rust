//! The ONNX sessions of UtauV's AutoPitch (`AutoPitchEdit.cs`, `AutoPitchLegacyEdit.cs`). The
//! feature building and curve fitting are in `openutau_doc::editing`; these only run the models.

use std::collections::HashMap;
use std::path::Path;

use ort::value::DynValue;

use crate::onnx::{self, OnnxRunnerChoice, SharedSession};

/// `autopitch.onnx` on CPU: DirectML produces NaN for its note attention layer.
pub struct AutoPitchOnnx {
    session: SharedSession,
    input_names: Vec<String>,
}

impl AutoPitchOnnx {
    pub fn load(model_path: &Path) -> anyhow::Result<Self> {
        let session = onnx::session_from_file(model_path, OnnxRunnerChoice::Cpu)?;
        let input_names = session.inputs().iter().map(|i| i.name().to_string()).collect();
        Ok(AutoPitchOnnx { session: SharedSession::new(session), input_names })
    }

    pub fn input_names(&self) -> Vec<String> {
        self.input_names.clone()
    }

    /// A custom metadata entry (`autopitch_config_json`, `lyric_vocab_json`).
    pub fn metadata(&self, key: &str) -> Option<String> {
        self.session.lock().metadata().ok()?.custom(key)
    }

    /// The `pitd_base_residual` output for one chunk: `features` is `[1, channels, length]`, the
    /// ids `[1, length]`, `style_id` `[1]`.
    pub fn run(
        &self,
        features: &[f32],
        channels: usize,
        length: usize,
        lyric: Option<(&str, &[i64])>,
        note_idx: Option<&[i64]>,
        style_id: Option<f32>,
    ) -> anyhow::Result<Vec<f32>> {
        let mut inputs: Vec<(String, DynValue)> = vec![("features".into(), onnx::tensor(&[1, channels, length], features.to_vec())?)];
        if let Some((name, ids)) = lyric {
            inputs.push((name.into(), onnx::tensor(&[1, length], ids.to_vec())?));
        }
        if let Some(ids) = note_idx {
            inputs.push(("note_idx".into(), onnx::tensor(&[1, length], ids.to_vec())?));
        }
        if let Some(style) = style_id {
            inputs.push(("style_id".into(), onnx::tensor(&[1], vec![style])?));
        }
        self.session.run(|session| {
            let outputs = session.run(inputs)?;
            onnx::extract::<f32>(onnx::output(&outputs, "pitd_base_residual")?)
        })
    }
}

/// The legacy per-note model; `new InferenceSession(path)` in the original, so CPU.
pub struct AutoPitchLegacyOnnx {
    session: SharedSession,
}

impl AutoPitchLegacyOnnx {
    /// Loads `autopitch.onnx` and the `phoneme_to_idx` table of `phoneme_vocab.yaml` from `dir`.
    pub fn load(dir: &Path) -> anyhow::Result<(Self, HashMap<String, i64>)> {
        let vocab = load_legacy_vocab(&dir.join("phoneme_vocab.yaml"))?;
        let session = onnx::session_from_file(&dir.join("autopitch.onnx"), OnnxRunnerChoice::Cpu)?;
        Ok((AutoPitchLegacyOnnx { session: SharedSession::new(session) }, vocab))
    }

    /// `pitch_params` and its last dimension.
    pub fn run(&self, note_features: &[f32], phoneme_indices: &[i64], note_count: usize) -> anyhow::Result<(Vec<f32>, usize)> {
        let inputs: Vec<(&str, DynValue)> = vec![
            ("note_features", onnx::tensor(&[1, note_count, 7], note_features.to_vec())?),
            ("phoneme_indices", onnx::tensor(&[1, note_count], phoneme_indices.to_vec())?),
        ];
        self.session.run(|session| {
            let outputs = session.run(inputs)?;
            let (shape, values) = onnx::extract_shaped::<f32>(onnx::output(&outputs, "pitch_params")?)?;
            Ok((values, shape.get(2).copied().unwrap_or(0)))
        })
    }
}

fn load_legacy_vocab(path: &Path) -> anyhow::Result<HashMap<String, i64>> {
    let yaml: serde_yaml::Value = serde_yaml::from_str(&std::fs::read_to_string(path)?)?;
    parse_legacy_vocab(&yaml)
}

/// Keys and values as strings, unparsable values as 0, like the original's `ToDictionary`.
fn parse_legacy_vocab(yaml: &serde_yaml::Value) -> anyhow::Result<HashMap<String, i64>> {
    let Some(table) = yaml.get("phoneme_to_idx").and_then(|v| v.as_mapping()) else {
        anyhow::bail!("Could not parse 'phoneme_to_idx' dictionary from phoneme_vocab.yaml");
    };
    let text = |v: &serde_yaml::Value| match v {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        _ => String::new(),
    };
    let vocab: HashMap<String, i64> = table.iter().map(|(k, v)| (text(k), text(v).trim().parse::<i32>().unwrap_or(0) as i64)).collect();
    if !vocab.contains_key("<UNK>") {
        log::warn!("'<UNK>' token not found in phoneme_vocab.yaml. AutoPitch might behave unexpectedly for unknown phonemes.");
    }
    Ok(vocab)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_vocab_reads_the_phoneme_table() {
        let yaml: serde_yaml::Value = serde_yaml::from_str("phoneme_to_idx:\n  <UNK>: 1\n  a: 2\n  ka: x\n").unwrap();
        let vocab = parse_legacy_vocab(&yaml).unwrap();
        assert_eq!(vocab.get("<UNK>"), Some(&1));
        assert_eq!(vocab.get("a"), Some(&2));
        assert_eq!(vocab.get("ka"), Some(&0));
        assert!(parse_legacy_vocab(&serde_yaml::from_str("other: 1").unwrap()).is_err());
    }
}
