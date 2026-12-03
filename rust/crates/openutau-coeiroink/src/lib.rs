//! COEIROINK singers, renderer and phonemizers (C# `OpenUtau.Core.Coeiroink`): the speaker's
//! styles run as locally exported ONNX models, revoiced by the pc-nsf-hifigan vocoder.

pub mod config;
pub mod kana;
pub mod mel_warp;
pub mod model;
pub mod phonemizer;
pub mod renderer;
pub mod singer;
pub mod timeline;

use std::sync::Arc;

use openutau_classic::SingerManager;
use openutau_core::api::{register_factories, PhonemizerFactory};
use openutau_core::ustx::USingerType;

pub use config::{ensure_character_files, is_coeiroink_folder, CoeiroinkConfig};
pub use phonemizer::{CoeiroinkPhonemizer, CoeiroinkPlusPhonemizer};
pub use renderer::{CoeiroinkRenderer, COEIROINK};
pub use singer::CoeiroinkSinger;

/// The default phonemizer written into the character.yaml of a COEIROINK folder.
pub const DEFAULT_PHONEMIZER: &str = "OpenUtau.Core.Coeiroink.CoeiroinkPhonemizer";

pub fn phonemizer_factories() -> Vec<PhonemizerFactory> {
    vec![
        PhonemizerFactory::new(DEFAULT_PHONEMIZER, "COEIROINK Japanese Phonemizer", "COEIROINK JA", "", "JA", || Box::new(CoeiroinkPhonemizer)),
        PhonemizerFactory::new("OpenUtau.Core.Coeiroink.CoeiroinkPlusPhonemizer", "COEIROINK Japanese Phonemizer Plus", "COEIROINK JA+", "", "JA", || {
            Box::new(CoeiroinkPlusPhonemizer)
        }),
    ]
}

/// Registers the singer type, the renderer and the phonemizers.
pub fn register_all() {
    SingerManager::inst().register_voicebank_factory(USingerType::Coeiroink, Arc::new(CoeiroinkSinger::create));
    openutau_render::renderers::register_renderer(COEIROINK, Arc::new(CoeiroinkRenderer));
    register_factories(phonemizer_factories());
}
