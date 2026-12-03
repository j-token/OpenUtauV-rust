//! The ONNX sessions of `openutau-ml` behind the AutoPitch traits of `openutau-doc`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use openutau_doc::editing::{self, AutoPitchInputs, AutoPitchLegacyModel, AutoPitchModel};
use openutau_ml::autopitch::{AutoPitchLegacyOnnx, AutoPitchOnnx};

struct Model(AutoPitchOnnx);

impl AutoPitchModel for Model {
    fn input_names(&self) -> Vec<String> {
        self.0.input_names()
    }

    fn metadata(&self, key: &str) -> Option<String> {
        self.0.metadata(key)
    }

    fn run(&self, inputs: &AutoPitchInputs) -> anyhow::Result<Vec<f32>> {
        let lyric = inputs.lyric.as_ref().map(|(name, ids)| (name.as_str(), ids.as_slice()));
        self.0.run(&inputs.features, inputs.channels, inputs.length, lyric, inputs.note_idx.as_deref(), inputs.style_id)
    }
}

struct LegacyModel(AutoPitchLegacyOnnx);

impl AutoPitchLegacyModel for LegacyModel {
    fn run(&self, note_features: &[f32], phoneme_indices: &[i64], note_count: usize) -> anyhow::Result<(Vec<f32>, usize)> {
        self.0.run(note_features, phoneme_indices, note_count)
    }
}

pub fn register_loaders() {
    editing::register_auto_pitch_model_loader(Arc::new(|path: &Path| {
        let model: Arc<dyn AutoPitchModel> = Arc::new(Model(AutoPitchOnnx::load(path)?));
        Ok(model)
    }));
    editing::register_auto_pitch_legacy_loader(Arc::new(|dir: &Path| {
        let (session, vocab): (AutoPitchLegacyOnnx, HashMap<String, i64>) = AutoPitchLegacyOnnx::load(dir)?;
        let model: Arc<dyn AutoPitchLegacyModel> = Arc::new(LegacyModel(session));
        Ok((model, vocab))
    }));
}
