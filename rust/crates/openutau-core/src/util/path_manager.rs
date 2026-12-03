use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use unicode_segmentation::UnicodeSegmentation;

use crate::util::preferences;

/// Application folders, resolved once per process like the C# `PathManager.Inst`.
#[derive(Clone, Debug)]
pub struct PathManager {
    /// The executable's folder, or the folder above it when it sits in `bin` folders.
    pub root_path: PathBuf,
    /// The executable's folder.
    pub binary_path: PathBuf,
    pub data_path: PathBuf,
    pub cache_path: PathBuf,
    /// Where prefs.json and note-defaults.json live, apart from the data folder in UtauV.
    pub prefs_dir: PathBuf,
    /// Folders whose data `LegacyDataMigration` moves into the data folder.
    pub legacy_data_sources: Vec<PathBuf>,
    pub home_path_is_ascii: bool,
    pub is_installed: bool,
    pub is_app_image: bool,
    pub app_image_path: Option<PathBuf>,
}

static INSTANCE: Lazy<PathManager> = Lazy::new(PathManager::detect);

const DATA_PATH_VARIABLE: &str = "OPENUTAU_DATA_PATH";
const APP_FOLDER: &str = "UtauV";

const CSHARP_PREFS_FILE: &str = "prefs.json";
const RUST_PREFS_FILE: &str = "prefs-rust.json";
const CSHARP_NOTE_PRESETS_FILE: &str = "note-defaults.json";
const RUST_NOTE_PRESETS_FILE: &str = "note-defaults-rust.json";

const SIZE_UNITS:[&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];

/// The Windows folders of a UtauV executable.
#[derive(Debug, PartialEq)]
struct WindowsLayout {
    data_path: PathBuf,
    prefs_dir: PathBuf,
    legacy_data_sources: Vec<PathBuf>,
    is_installed: bool,
}

impl PathManager {
    pub fn inst() -> &'static PathManager {
        &INSTANCE
    }

    /// The platform folders of C#, unless `OPENUTAU_DATA_PATH` names another data folder
    /// (for tests and captures that must not touch the user's preferences).
    fn detect() -> PathManager {
        let paths = Self::detect_platform();
        match env_non_empty(DATA_PATH_VARIABLE) {
            Some(data_path) => paths.with_data_path(PathBuf::from(data_path)),
            None => paths,
        }
    }

    /// Prefs move along, and so does the cache when it is the data folder's `Cache`, as on Windows.
    fn with_data_path(self, data_path: PathBuf) -> PathManager {
        let cache_path = if self.cache_path == self.data_path.join("Cache") { data_path.join("Cache") } else { self.cache_path };
        let home_path_is_ascii = self.home_path_is_ascii && is_ascii_text_elements(&data_path.to_string_lossy());
        PathManager { prefs_dir: data_path.clone(), data_path, cache_path, legacy_data_sources: Vec::new(), home_path_is_ascii, ..self }
    }

    fn detect_platform() -> PathManager {
        let binary_path = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let (root_path, bin_chain) = root_above_bin_folders(&binary_path);
        let home = home_dir();
        // macOS and AppImage keep prefs in the data folder: UtauV's root there is inside the read-only bundle.
        if cfg!(target_os = "macos") {
            let data_path = home.join("Library").join(APP_FOLDER);
            let cache_path = home.join("Library").join("Caches").join(APP_FOLDER);
            let old_cache = data_path.join("Cache");
            if old_cache.is_dir() {
                let _ = std::fs::remove_dir_all(&old_cache);
            }
            return PathManager {
                root_path,
                binary_path,
                prefs_dir: data_path.clone(),
                data_path,
                cache_path,
                legacy_data_sources: Vec::new(),
                home_path_is_ascii: true,
                is_installed: false,
                is_app_image: false,
                app_image_path: None,
            };
        }
        if cfg!(target_os = "linux") {
            let app_image_path = env_non_empty("APPIMAGE").map(PathBuf::from);
            let is_app_image = app_image_path.is_some() && std::env::var("IS_UTAUV_APPIMAGE").is_ok_and(|v| v.eq_ignore_ascii_case("true"));
            let (data_path, cache_path, prefs_dir) = if app_image_path.is_some() {
                let data_home = env_non_empty("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local").join("share"));
                let cache_home = env_non_empty("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".cache"));
                let data_path = data_home.join(APP_FOLDER);
                (data_path.clone(), cache_home.join(APP_FOLDER), data_path)
            } else {
                let data_path = root_path.join("Data");
                (data_path.clone(), data_path.join("Cache"), root_path.clone())
            };
            return PathManager {
                root_path,
                binary_path,
                data_path,
                cache_path,
                prefs_dir,
                legacy_data_sources: Vec::new(),
                home_path_is_ascii: true,
                is_installed: false,
                is_app_image,
                app_image_path,
            };
        }
        let layout = windows_layout(&binary_path, &root_path, bin_chain, &documents_dir(&home).join(APP_FOLDER));
        let home_path_is_ascii = is_ascii_text_elements(&layout.data_path.to_string_lossy());
        PathManager {
            root_path,
            binary_path,
            cache_path: layout.data_path.join("Cache"),
            data_path: layout.data_path,
            prefs_dir: layout.prefs_dir,
            legacy_data_sources: layout.legacy_data_sources,
            home_path_is_ascii,
            is_installed: layout.is_installed,
            is_app_image: false,
            app_image_path: None,
        }
    }

    pub fn singers_path_old(&self) -> PathBuf {
        self.data_path.join("Content").join("Singers")
    }
    pub fn singers_path(&self) -> PathBuf {
        self.data_path.join("Singers")
    }
    pub fn additional_singers_path(&self) -> String {
        preferences::get().additional_singer_path.clone()
    }
    pub fn singers_install_path(&self) -> PathBuf {
        let prefs = preferences::get();
        if prefs.install_to_additional_singers_path && !prefs.additional_singer_path.is_empty() {
            PathBuf::from(&prefs.additional_singer_path)
        } else {
            self.singers_path()
        }
    }
    pub fn resamplers_path(&self) -> PathBuf {
        self.data_path.join("Resamplers")
    }
    /// The data folder's resamplers, then `AdditionalResamplerPath` when it exists.
    pub fn resamplers_paths(&self) -> Vec<PathBuf> {
        let mut list = vec![self.resamplers_path()];
        let additional = PathBuf::from(&preferences::get().additional_resampler_path);
        if !additional.as_os_str().is_empty() && additional.is_dir() && !list.contains(&additional) {
            list.push(additional);
        }
        list
    }
    pub fn wavtools_path(&self) -> PathBuf {
        self.data_path.join("Wavtools")
    }
    pub fn dependency_path(&self) -> PathBuf {
        self.data_path.join("Dependencies")
    }
    pub fn plugins_path(&self) -> PathBuf {
        self.data_path.join("Plugins")
    }
    pub fn dictionaries_path(&self) -> PathBuf {
        self.data_path.join("Dictionaries")
    }
    pub fn templates_path(&self) -> PathBuf {
        self.data_path.join("Templates")
    }
    pub fn logs_path(&self) -> PathBuf {
        self.data_path.join("Logs")
    }
    pub fn log_file_path(&self) -> PathBuf {
        self.data_path.join("Logs").join("log.txt")
    }
    pub fn prefs_file_path(&self) -> PathBuf {
        self.prefs_dir.join(RUST_PREFS_FILE)
    }

    /// Copies UtauV's prefs.json and note-defaults.json to this port's own files the first time,
    /// so that saving here never rewrites UtauV's settings.
    pub fn copy_csharp_settings(&self) {
        for (csharp_file, rust_file) in [(CSHARP_PREFS_FILE, RUST_PREFS_FILE), (CSHARP_NOTE_PRESETS_FILE, RUST_NOTE_PRESETS_FILE)] {
            let (from, to) = (self.prefs_dir.join(csharp_file), self.prefs_dir.join(rust_file));
            if to.exists() || !from.is_file() {
                continue;
            }
            match std::fs::copy(&from, &to) {
                Ok(_) => log::info!("Copied {} to {}.", from.display(), to.display()),
                Err(e) => log::error!("Failed to copy {} to {}: {e}", from.display(), to.display()),
            }
        }
    }
    pub fn themes_path(&self) -> PathBuf {
        self.data_path.join("Themes")
    }
    pub fn singer_themes_path(&self) -> PathBuf {
        self.data_path.join("SingerThemes")
    }
    pub fn note_presets_file_path(&self) -> PathBuf {
        self.prefs_dir.join(RUST_NOTE_PRESETS_FILE)
    }
    /// Where OpenUtau kept the note defaults, read when note-defaults.json does not exist yet.
    pub fn legacy_note_presets_file_path(&self) -> PathBuf {
        self.data_path.join("notepresets.json")
    }
    pub fn backups_path(&self) -> PathBuf {
        self.data_path.join("Backups")
    }

    pub fn singers_paths(&self) -> Vec<PathBuf> {
        let mut list = vec![self.singers_path()];
        let old = self.singers_path_old();
        if old.is_dir() {
            list.push(old);
        }
        let additional = PathBuf::from(self.additional_singers_path());
        if !additional.as_os_str().is_empty() && additional.is_dir() {
            list.push(additional);
        }
        let mut distinct = Vec::with_capacity(list.len());
        for path in list {
            if !distinct.contains(&path) {
                distinct.push(path);
            }
        }
        distinct
    }

    /// `same_name_part_count` is how many voice parts in the project share `part_name`.
    pub fn get_part_save_path(&self, export_path: &Path, part_name: &str, part_no: usize, same_name_part_count: usize) -> PathBuf {
        let dir = export_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let _ = std::fs::create_dir_all(&dir);
        let file_name = file_stem(export_path);
        let mut name = replace_invalid_file_chars(part_name);
        if same_name_part_count > 1 {
            name.push_str(&format!("_{part_no:02}"));
        }
        dir.join(format!("{file_name}_{name}.ust"))
    }

    /// `same_name_track_count` is how many tracks in the project share `track_name`.
    pub fn get_export_path(&self, export_path: &Path, track_name: &str, track_no: i32, same_name_track_count: usize) -> PathBuf {
        let dir = export_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let _ = std::fs::create_dir_all(&dir);
        let file_name = file_stem(export_path);
        let mut name = replace_invalid_file_chars(track_name);
        if same_name_track_count > 1 {
            name.push_str(&format!("_{track_no:02}"));
        }
        dir.join(format!("{file_name}_{name}.wav"))
    }

    /// The cache, then the `Cache` folders left in legacy data sources.
    pub fn cache_paths(&self) -> Vec<PathBuf> {
        let legacy = self.legacy_data_sources.iter().map(|source| source.join("Cache")).filter(|path| !same_path(path, &self.cache_path) && path.is_dir());
        std::iter::once(self.cache_path.clone()).chain(legacy).collect()
    }

    /// Deletes the cache contents. Stopping playback and dropping render state is the caller's job.
    pub fn clear_cache(&self) {
        for cache_path in self.cache_paths() {
            let Ok(entries) = std::fs::read_dir(&cache_path) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let result = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
                if let Err(e) = result {
                    log::error!("Failed to delete {}: {e}", path.display());
                }
            }
        }
    }

    pub fn get_cache_size(&self) -> String {
        let mut size = self.cache_paths().iter().map(|path| dir_size(path)).sum::<u64>() as f64;
        let mut order = 0;
        while size >= 1024.0 && order < SIZE_UNITS.len() - 1 {
            order += 1;
            size /= 1024.0;
        }
        format!("{}{}", format_up_to_two_decimals(size), SIZE_UNITS[order])
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn home_dir() -> PathBuf {
    env_non_empty("HOME")
        .or_else(|| env_non_empty("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// The executable's folder climbed past every folder named `bin`, and the `bin` folders it passed.
fn root_above_bin_folders(binary_path: &Path) -> (PathBuf, Vec<PathBuf>) {
    let mut root = binary_path.to_path_buf();
    let mut chain = Vec::new();
    while root.file_name().is_some_and(|name| name.eq_ignore_ascii_case("bin")) {
        let Some(parent) = root.parent() else { break };
        let parent = parent.to_path_buf();
        chain.push(std::mem::replace(&mut root, parent));
    }
    (root, chain)
}

/// UtauV's Windows rules: an installed copy keeps prefs in `Documents\UtauV` and data in its `Data`;
/// a portable copy in `bin` folders keeps prefs in the root and data in the root's `Data`; any other
/// copy keeps both next to the executable. A portable copy that has not saved its own prefs.json
/// yet takes over an installed UtauV (C# or Rust), so settings and singers carry over on the first run.
fn windows_layout(binary_path: &Path, root_path: &Path, bin_chain: Vec<PathBuf>, documents_app_dir: &Path) -> WindowsLayout {
    let installed = WindowsLayout { data_path: documents_app_dir.join("Data"), prefs_dir: documents_app_dir.to_path_buf(), legacy_data_sources: Vec::new(), is_installed: true };
    if binary_path.join("installed.txt").is_file() || root_path.join("installed.txt").is_file() {
        return installed;
    }
    let portable = if same_path(root_path, binary_path) {
        WindowsLayout { data_path: binary_path.to_path_buf(), prefs_dir: binary_path.to_path_buf(), legacy_data_sources: Vec::new(), is_installed: false }
    } else {
        let mut legacy_data_sources = bin_chain;
        legacy_data_sources.push(root_path.to_path_buf());
        WindowsLayout { data_path: root_path.join("Data"), prefs_dir: root_path.to_path_buf(), legacy_data_sources, is_installed: false }
    };
    let has_settings = |dir: &Path| dir.join(RUST_PREFS_FILE).is_file() || dir.join(CSHARP_PREFS_FILE).is_file();
    if !has_settings(&portable.prefs_dir) && has_settings(&installed.prefs_dir) {
        return WindowsLayout { is_installed: false, ..installed };
    }
    portable
}

/// Windows paths compare ignoring case and a trailing separator, like C# `TrimEndingDirectorySeparator`.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let trim = |path: &Path| path.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    trim(a) == trim(b)
}

/// .NET `SpecialFolder.Personal`, which follows a Documents folder moved to OneDrive or another drive.
fn documents_dir(home: &Path) -> PathBuf {
    dirs::document_dir().unwrap_or_else(|| home.join("Documents"))
}

fn is_ascii_text_elements(text: &str) -> bool {
    text.graphemes(true).all(|g| {
        let mut chars = g.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if (c as u32) < 128)
    })
}

fn file_stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Hand-written equivalent of the C# regex
/// `[\x00-\x1f<>:"/\\|?*]|^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9]|CLOCK\$)(\.|$)|[\.]$` (ignore case), replaced by `_`.
fn replace_invalid_file_chars(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    if let Some(len) = reserved_device_prefix_len(name) {
        out.push('_');
        rest = &name[len..];
    }
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        let is_last = chars.peek().is_none();
        let is_invalid = (c as u32) < 0x20 || "<>:\"/\\|?*".contains(c) || (c == '.' && is_last);
        out.push(if is_invalid { '_' } else { c });
    }
    out
}

fn reserved_device_prefix_len(name: &str) -> Option<usize> {
    let upper = name.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    let device_len = if ["CON", "PRN", "AUX", "NUL"].iter().any(|d| upper.starts_with(d)) {
        3
    } else if (upper.starts_with("COM") || upper.starts_with("LPT")) && bytes.get(3).is_some_and(u8::is_ascii_digit) {
        4
    } else if upper.starts_with("CLOCK$") {
        6
    } else {
        return None;
    };
    match bytes.get(device_len) {
        None => Some(device_len),
        Some(b'.') => Some(device_len + 1),
        Some(_) => None,
    }
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => dir_size(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

/// .NET custom format `0.##`.
fn format_up_to_two_decimals(value: f64) -> String {
    let text = format!("{:.2}", value);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(data_path: &str, cache_path: &str) -> PathManager {
        PathManager {
            root_path: PathBuf::from("app"),
            binary_path: PathBuf::from("app"),
            data_path: PathBuf::from(data_path),
            cache_path: PathBuf::from(cache_path),
            prefs_dir: PathBuf::from("app"),
            legacy_data_sources: vec![PathBuf::from("app/bin")],
            home_path_is_ascii: true,
            is_installed: false,
            is_app_image: false,
            app_image_path: None,
        }
    }

    #[test]
    fn another_data_folder_takes_prefs_and_the_cache_under_it_along() {
        let moved = paths("app", "app/Cache").with_data_path(PathBuf::from("test-data"));

        assert_eq!(moved.prefs_file_path(), Path::new("test-data/prefs-rust.json"));
        assert_eq!(moved.note_presets_file_path(), Path::new("test-data/note-defaults-rust.json"));
        assert_eq!(moved.cache_path, Path::new("test-data/Cache"));
        assert!(moved.legacy_data_sources.is_empty());
    }

    #[test]
    fn another_data_folder_leaves_a_separate_cache_folder() {
        let moved = paths("share/OpenUtau", "cache/OpenUtau").with_data_path(PathBuf::from("test-data"));

        assert_eq!(moved.cache_path, Path::new("cache/OpenUtau"));
    }

    #[test]
    fn cache_paths_add_existing_legacy_caches() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(bin.join("Cache")).unwrap();
        let mut paths = paths("data", "data/Cache");
        paths.legacy_data_sources = vec![bin.clone(), dir.path().join("missing")];

        assert_eq!(paths.cache_paths(), vec![PathBuf::from("data/Cache"), bin.join("Cache")]);
    }

    struct Install {
        dir: tempfile::TempDir,
        documents_app_dir: PathBuf,
    }

    impl Install {
        fn new() -> Install {
            let dir = tempfile::tempdir().unwrap();
            let documents_app_dir = dir.path().join("Documents").join("UtauV");
            std::fs::create_dir_all(&documents_app_dir).unwrap();
            Install { dir, documents_app_dir }
        }

        /// The layout of an executable at `relative_exe_dir` under the temporary folder.
        fn layout(&self, relative_exe_dir: &str) -> (PathBuf, WindowsLayout) {
            let binary_path = self.dir.path().join(relative_exe_dir);
            std::fs::create_dir_all(&binary_path).unwrap();
            let (root, chain) = root_above_bin_folders(&binary_path);
            (root.clone(), windows_layout(&binary_path, &root, chain, &self.documents_app_dir))
        }
    }

    #[test]
    fn installed_copy_keeps_prefs_in_documents_and_data_below_it() {
        let install = Install::new();
        std::fs::create_dir_all(install.dir.path().join("app")).unwrap();
        std::fs::write(install.dir.path().join("app").join("installed.txt"), "yes").unwrap();

        let (_, layout) = install.layout("app");

        assert_eq!(layout.prefs_dir, install.documents_app_dir);
        assert_eq!(layout.data_path, install.documents_app_dir.join("Data"));
        assert!(layout.is_installed);
    }

    #[test]
    fn portable_copy_in_bin_folders_uses_the_root_and_its_data_folder() {
        let install = Install::new();

        let (root, layout) = install.layout("UtauV/bin/bin");

        assert_eq!(root, install.dir.path().join("UtauV"));
        assert_eq!(layout.prefs_dir, root);
        assert_eq!(layout.data_path, root.join("Data"));
        assert_eq!(layout.legacy_data_sources, vec![root.join("bin").join("bin"), root.join("bin"), root.clone()]);
    }

    #[test]
    fn portable_copy_outside_bin_keeps_everything_next_to_the_executable() {
        let install = Install::new();

        let (root, layout) = install.layout("UtauV");

        assert_eq!(layout.prefs_dir, root);
        assert_eq!(layout.data_path, root);
        assert!(layout.legacy_data_sources.is_empty());
    }

    #[test]
    fn first_portable_run_takes_over_an_installed_utauv() {
        let install = Install::new();
        std::fs::write(install.documents_app_dir.join("prefs.json"), "{}").unwrap();

        let (_, layout) = install.layout("UtauV");

        assert_eq!(layout.prefs_dir, install.documents_app_dir);
        assert_eq!(layout.data_path, install.documents_app_dir.join("Data"));
        assert!(!layout.is_installed);
    }

    #[test]
    fn utauv_settings_are_copied_once_and_left_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("prefs.json"), r#"{"Beta":true}"#).unwrap();
        std::fs::write(dir.path().join("note-defaults-rust.json"), "rust").unwrap();
        std::fs::write(dir.path().join("note-defaults.json"), "csharp").unwrap();
        let paths = paths("", "").with_data_path(dir.path().to_path_buf());

        paths.copy_csharp_settings();

        assert_eq!(std::fs::read_to_string(paths.prefs_file_path()).unwrap(), r#"{"Beta":true}"#);
        assert_eq!(std::fs::read_to_string(paths.note_presets_file_path()).unwrap(), "rust");
        assert_eq!(std::fs::read_to_string(dir.path().join("prefs.json")).unwrap(), r#"{"Beta":true}"#);
    }

    #[test]
    fn portable_copy_with_its_own_prefs_keeps_its_folder() {
        let install = Install::new();
        std::fs::write(install.documents_app_dir.join("prefs.json"), "{}").unwrap();
        let (root, _) = install.layout("UtauV");
        std::fs::write(root.join("prefs.json"), "{}").unwrap();

        let (_, layout) = install.layout("UtauV");

        assert_eq!(layout.data_path, root);
    }

    #[test]
    fn invalid_file_characters_are_replaced() {
        assert_eq!(replace_invalid_file_chars("a/b:c"), "a_b_c");
        assert_eq!(replace_invalid_file_chars("CON"), "_");
        assert_eq!(replace_invalid_file_chars("con.txt"), "_txt");
        assert_eq!(replace_invalid_file_chars("CONSOLE"), "CONSOLE");
        assert_eq!(replace_invalid_file_chars("track."), "track_");
    }

    #[test]
    fn cache_size_uses_up_to_two_decimals() {
        assert_eq!(format_up_to_two_decimals(1.5), "1.5");
        assert_eq!(format_up_to_two_decimals(2.0), "2");
        assert_eq!(format_up_to_two_decimals(1.256), "1.26");
    }
}
