//! C# `CoeiroinkModel`: a style's exported duration and synthesis ONNX models.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use once_cell::sync::Lazy;
use openutau_core::util::simplex_noise::DotNetRandom;
use openutau_ml::onnx::{self, OnnxRunnerChoice, SharedSession};
use parking_lot::Mutex;

use crate::config::{CoeiroinkModelConfig, CoeiroinkStyle, EXPORTER_URL};

pub const FLOW_NOISE_SCALE: f32 = 0.333;
pub const DURATION_NOISE_SCALE: f32 = 0.333;

static CACHE: Lazy<Mutex<HashMap<PathBuf, Arc<CoeiroinkModel>>>> = Lazy::new(Default::default);

pub struct CoeiroinkModel {
    pub config: CoeiroinkModelConfig,
    pub token_ids: HashMap<String, i64>,
    duration: SharedSession,
    synth: SharedSession,
}

/// The models of a style that has not been exported.
#[derive(Debug)]
pub struct ModelNotFound(pub String);

impl std::fmt::Display for ModelNotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModelNotFound {}

/// .NET `Random.NextDouble`.
pub fn next_double(random: &mut DotNetRandom) -> f64 {
    random.next() as f64 * (1.0 / i32::MAX as f64)
}

/// `NextGaussian`: Box-Muller.
pub fn next_gaussian(random: &mut DotNetRandom) -> f64 {
    let u1 = 1.0 - next_double(random);
    let u2 = next_double(random);
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

/// `count` gaussian samples of the seeded .NET generator, scaled.
pub fn gaussian_noise(seed: i32, count: usize, scale: f32) -> Vec<f32> {
    let mut random = DotNetRandom::new(seed);
    (0..count).map(|_| (next_gaussian(&mut random) * scale as f64) as f32).collect()
}

impl CoeiroinkModel {
    fn new(style: &CoeiroinkStyle) -> anyhow::Result<Self> {
        if !style.is_exported() {
            return Err(ModelNotFound(format!(
                "ONNX models for the COEIROINK style \"{}\" were not found in {}. Export them with the tool from {EXPORTER_URL}",
                style.name,
                style.model_dir.display()
            ))
            .into());
        }
        let config = CoeiroinkModelConfig::load(&style.config_path())?;
        let token_ids = config.token_ids();
        let duration = SharedSession::new(onnx::session_from_file(&style.duration_model_path(), OnnxRunnerChoice::Default)?);
        let synth = SharedSession::new(onnx::session_from_file(&style.synth_model_path(), OnnxRunnerChoice::Default)?);
        Ok(CoeiroinkModel { config, token_ids, duration, synth })
    }

    /// `Get`: one instance per model folder.
    pub fn get(style: &CoeiroinkStyle) -> anyhow::Result<Arc<CoeiroinkModel>> {
        let mut cache = CACHE.lock();
        if let Some(model) = cache.get(&style.model_dir) {
            return Ok(model.clone());
        }
        let model = Arc::new(Self::new(style)?);
        cache.insert(style.model_dir.clone(), model.clone());
        Ok(model)
    }

    pub fn evict(model_dir: &std::path::Path) {
        CACHE.lock().remove(model_dir);
    }

    /// `TryEncode`: `None` when a token is not in the model's list.
    pub fn try_encode(&self, tokens: &[String]) -> Option<Vec<i64>> {
        tokens.iter().map(|t| self.token_ids.get(t).copied()).collect()
    }

    pub fn predict_durations(&self, ids: &[i64], seed: i32) -> anyhow::Result<Vec<f32>> {
        let noise = gaussian_noise(seed, 2 * ids.len(), DURATION_NOISE_SCALE);
        let text = onnx::tensor(&[1, ids.len()], ids.to_vec())?;
        let noise = onnx::tensor(&[1, 2, ids.len()], noise)?;
        self.duration.run(|session| {
            let outputs = session.run(vec![("text", text), ("noise", noise)])?;
            onnx::extract::<f32>(&outputs[0])
        })
    }

    pub fn synthesize(&self, ids: &[i64], frames: &[i32], seed: i32, noise_scale: f32) -> anyhow::Result<Vec<f32>> {
        let total_frames = frames.iter().sum::<i32>().max(0) as usize;
        let channels = self.config.hidden_channels.max(0) as usize;
        let noise = gaussian_noise(seed, channels * total_frames, 1.0);
        let text = onnx::tensor(&[1, ids.len()], ids.to_vec())?;
        let duration = onnx::tensor(&[ids.len()], frames.iter().map(|&f| f as f32).collect())?;
        let noise = onnx::tensor(&[1, channels, total_frames], noise)?;
        let noise_scale = onnx::scalar_tensor(noise_scale)?;
        self.synth.run(|session| {
            let outputs = session.run(vec![("text", text), ("duration", duration), ("noise", noise), ("noise_scale", noise_scale)])?;
            onnx::extract::<f32>(&outputs[0])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_follows_the_dotnet_generator() {
        let mut random = DotNetRandom::new(0);
        let first = next_double(&mut random);

        assert!((0.0..1.0).contains(&first));
        assert_eq!(gaussian_noise(42, 4, 1.0), gaussian_noise(42, 4, 1.0));
        assert_ne!(gaussian_noise(42, 4, 1.0), gaussian_noise(43, 4, 1.0));
        let scaled = gaussian_noise(42, 4, 0.5);
        let plain = gaussian_noise(42, 4, 1.0);
        assert!(scaled.iter().zip(&plain).all(|(s, p)| (s * 2.0 - p).abs() < 1e-6));
    }

    #[test]
    fn styles_without_models_are_not_found() {
        let style = CoeiroinkStyle { name: "a".into(), model_dir: PathBuf::from("missing"), ..Default::default() };

        let error = CoeiroinkModel::get(&style).err().unwrap();

        assert!(error.downcast_ref::<ModelNotFound>().is_some());
        assert!(error.to_string().starts_with("ONNX models for the COEIROINK style \"a\" were not found in missing."));
    }
}
