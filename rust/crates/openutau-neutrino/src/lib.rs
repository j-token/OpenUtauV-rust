//! NEUTRINO singers, renderer and label phonemizer (C# `OpenUtau.Core.Neutrino`), run through
//! the NEUTRINO executables installed under the dependency folder.

pub mod phonemizer;
pub mod process;
pub mod renderer;
pub mod singer;
pub mod toml_data;
pub mod utils;

use std::sync::Arc;

use openutau_classic::SingerManager;
use openutau_core::api::{register_factories, PhonemizerFactory};
use openutau_core::ustx::USingerType;

pub use phonemizer::NeutrinoLabelPhonemizer;
pub use renderer::{NeutrinoRenderer, NEUTRINO};
pub use singer::NeutrinoSinger;
pub use toml_data::{TomlData, TomlValue};

pub fn phonemizer_factories() -> Vec<PhonemizerFactory> {
    vec![PhonemizerFactory::new("OpenUtau.Core.Neutrino.NeutrinoLabelPhonemizer", "Neutrino Label Phonemizer", "NEUTRINO", "", "", || {
        Box::new(NeutrinoLabelPhonemizer::default())
    })]
}

/// Registers the singer type, the renderer and the phonemizer.
pub fn register_all() {
    SingerManager::inst().register_voicebank_factory(USingerType::Neutrino, Arc::new(NeutrinoSinger::create));
    openutau_render::renderers::register_renderer(NEUTRINO, Arc::new(NeutrinoRenderer::default()));
    register_factories(phonemizer_factories());
}
