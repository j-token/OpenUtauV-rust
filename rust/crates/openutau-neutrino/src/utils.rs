//! C# `NeutrinoUtils`: NEUTRINO installations placed under the dependency folder.

use std::path::{Path, PathBuf};

use openutau_core::util::path_manager::PathManager;

pub const CONF_FILE: &str = "japanese.utf_8.conf";
pub const TABLE_FILE: &str = "japanese.utf_8.table";

const BASE_DIR_NAME: &str = "NEUTRINO";
const V27_DIR_NAME: &str = "NEUTRINO_v27";
const V3_DIR_NAME: &str = "NEUTRINO_v3";

type Version = (u32, u32, u32, u32);

const V27_MIN: Version = (2, 7, 0, 0);
const V27_MAX: Version = (2, 7, 1, 0);
const V3_MIN: Version = (3, 2, 0, 0);
const V3_MAX: Version = (4, 0, 0, 0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NeutrinoVersion {
    #[default]
    Unsupported,
    V27,
    V3,
}

/// .NET `Version.TryParse`: two to four non-negative integer components.
fn parse_dotnet_version(text: &str) -> Option<Vec<u32>> {
    let parts: Vec<&str> = text.split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    parts.iter().map(|p| p.trim().trim_start_matches('+').parse::<u32>().ok().filter(|_| !p.trim().is_empty())).collect()
}

/// `TryParseVersion`: "v3.2.2" or "3.2", a suffix after `-`, `+`, ` ` or `_` dropped and missing
/// components read as 0.
pub fn try_parse_version(singer_version: &str) -> Option<Version> {
    if singer_version.is_empty() {
        return None;
    }
    let mut text = singer_version.trim();
    if text.starts_with(['v', 'V']) {
        text = &text[1..];
    }
    if let Some(suffix) = text.find(['-', '+', ' ', '_']) {
        text = &text[..suffix];
    }
    let parts = parse_dotnet_version(text)?;
    let part = |i: usize| parts.get(i).copied().unwrap_or(0);
    Some((part(0), part(1), part(2), part(3)))
}

pub fn detect_version(singer_version: &str) -> NeutrinoVersion {
    match try_parse_version(singer_version) {
        Some(v) if (V27_MIN..V27_MAX).contains(&v) => NeutrinoVersion::V27,
        Some(v) if (V3_MIN..V3_MAX).contains(&v) => NeutrinoVersion::V3,
        _ => NeutrinoVersion::Unsupported,
    }
}

/// `TryResolveBasePath` under `dependency_path`: a folder named "NEUTRINO" takes precedence over
/// the version specific folders.
pub fn resolve_base_path_in(dependency_path: &Path, singer_version: &str) -> Result<PathBuf, String> {
    let base_path = dependency_path.join(BASE_DIR_NAME);
    if base_path.is_dir() {
        return Ok(base_path);
    }
    let dir_name = match detect_version(singer_version) {
        NeutrinoVersion::V27 => V27_DIR_NAME,
        NeutrinoVersion::V3 => V3_DIR_NAME,
        NeutrinoVersion::Unsupported => return Err(format!("Unsupported NEUTRINO version: {singer_version}")),
    };
    let base_path = dependency_path.join(dir_name);
    if !base_path.is_dir() {
        return Err(format!("NEUTRINO not found at {}", base_path.display()));
    }
    Ok(base_path)
}

pub fn resolve_base_path(singer_version: &str) -> Result<PathBuf, String> {
    resolve_base_path_in(&PathManager::inst().dependency_path(), singer_version)
}

pub fn dic_path(base_path: &Path, file_name: &str) -> PathBuf {
    base_path.join("settings").join("dic").join(file_name)
}

/// `ModelDir`: the singer folder with a trailing slash, as NEUTRINO expects.
pub fn model_dir(location: &str) -> String {
    format!("{location}/")
}

/// Executable paths of a NEUTRINO installation. Paths not available on the platform are empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NeutrinoPaths {
    pub neutrino: PathBuf,
    pub neutrino_client: PathBuf,
    pub neutrino_server: PathBuf,
    pub nsf: PathBuf,
    pub world: PathBuf,
    pub vocoder_client: PathBuf,
    pub vocoder_server: PathBuf,
}

impl NeutrinoPaths {
    pub fn create(base_path: &Path) -> Self {
        let bin = base_path.join("bin");
        if cfg!(windows) {
            NeutrinoPaths {
                neutrino: bin.join("NEUTRINO.exe"),
                neutrino_client: bin.join("neutrino_client.exe"),
                neutrino_server: bin.join("neutrino_server.exe"),
                nsf: bin.join("NSF.exe"),
                world: bin.join("WORLD.exe"),
                vocoder_client: bin.join("vocoder_client.exe"),
                vocoder_server: bin.join("vocoder_server.exe"),
            }
        } else {
            NeutrinoPaths { neutrino: bin.join("NEUTRINO"), nsf: bin.join("NSF"), world: bin.join("WORLD"), ..Default::default() }
        }
    }

    pub fn has_client(&self) -> bool {
        !self.neutrino_client.as_os_str().is_empty() && self.neutrino_client.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_like_dotnet() {
        assert_eq!(try_parse_version("v3.2.2"), Some((3, 2, 2, 0)));
        assert_eq!(try_parse_version(" V2.7 "), Some((2, 7, 0, 0)));
        assert_eq!(try_parse_version("3.2.0-beta"), Some((3, 2, 0, 0)));
        assert_eq!(try_parse_version("3"), None);
        assert_eq!(try_parse_version("1.2.3.4.5"), None);
        assert_eq!(try_parse_version("a.b"), None);
        assert_eq!(try_parse_version(""), None);
    }

    #[test]
    fn versions_map_to_supported_ranges() {
        assert_eq!(detect_version("2.7.0"), NeutrinoVersion::V27);
        assert_eq!(detect_version("2.7.1"), NeutrinoVersion::Unsupported);
        assert_eq!(detect_version("v3.2"), NeutrinoVersion::V3);
        assert_eq!(detect_version("3.9.9.9"), NeutrinoVersion::V3);
        assert_eq!(detect_version("3.1"), NeutrinoVersion::Unsupported);
        assert_eq!(detect_version("4.0"), NeutrinoVersion::Unsupported);
    }

    #[test]
    fn base_folder_wins_over_versioned_folders() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("NEUTRINO_v3")).unwrap();

        assert_eq!(resolve_base_path_in(dir.path(), "3.2.2").unwrap(), dir.path().join("NEUTRINO_v3"));
        assert_eq!(resolve_base_path_in(dir.path(), "1.0").unwrap_err(), "Unsupported NEUTRINO version: 1.0");
        assert!(resolve_base_path_in(dir.path(), "2.7.0").unwrap_err().starts_with("NEUTRINO not found at "));

        std::fs::create_dir(dir.path().join("NEUTRINO")).unwrap();
        assert_eq!(resolve_base_path_in(dir.path(), "1.0").unwrap(), dir.path().join("NEUTRINO"));
        assert_eq!(dic_path(dir.path(), TABLE_FILE), dir.path().join("settings").join("dic").join(TABLE_FILE));
    }
}
