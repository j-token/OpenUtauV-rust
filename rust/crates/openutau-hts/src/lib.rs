//! HTS full-context labels shared by the label renderers and phonemizers (C# `OpenUtau.Core.Hts`,
//! `Util/HTS.cs` and `Util/HTSLabelFile.cs`).

pub mod context;
pub mod dictionary;
pub mod label;
pub mod phonemizer;
pub mod renderer;
pub mod util;

pub use context::{name_to_tone, octave_num, tone_name, write_int, HtsNote, HtsPhoneme, HtsPhrase, HtsSentence};
pub use dictionary::HtsDictionary;
