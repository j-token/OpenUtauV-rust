//! UtauV's `LegacyDataMigration`: moves data that older UtauV builds kept in the `bin` folders
//! next to the executable into the data folder, and prefs into the root.

use std::path::{Path, PathBuf};

use super::path_manager::{same_path, PathManager};

const ENTRIES: [&str; 13] = [
    "Singers", "Content", "Resamplers", "Wavtools", "Dependencies", "Plugins", "Dictionaries", "Templates", "Themes", "SingerThemes", "Backups", "Logs", "notepresets.json",
];

const ROOT_ENTRIES: [&str; 2] = ["prefs.json", "note-defaults.json"];

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    /// The entry being moved, empty once everything is moved.
    pub current: String,
}

pub struct LegacyDataMigration {
    data_path: PathBuf,
    root_path: PathBuf,
    sources: Vec<PathBuf>,
}

struct Unit {
    from: PathBuf,
    to: PathBuf,
    label: String,
}

impl LegacyDataMigration {
    pub fn new(data_path: &Path, sources: &[PathBuf], root_path: &Path) -> LegacyDataMigration {
        let mut distinct: Vec<PathBuf> = Vec::new();
        for source in sources {
            if !same_path(source, data_path) && !distinct.iter().any(|s| same_path(s, source)) {
                distinct.push(source.clone());
            }
        }
        LegacyDataMigration { data_path: data_path.to_path_buf(), root_path: root_path.to_path_buf(), sources: distinct }
    }

    pub fn for_current() -> LegacyDataMigration {
        let paths = PathManager::inst();
        LegacyDataMigration::new(&paths.data_path, &paths.legacy_data_sources, &paths.root_path)
    }

    pub fn is_needed(&self) -> bool {
        self.sources.iter().any(|source| {
            ENTRIES.iter().any(|entry| {
                let path = source.join(entry);
                path.is_file() || path.is_dir() && has_entries(&path)
            }) || self.is_root_entry_pending(source)
        })
    }

    fn is_root_entry_pending(&self, source: &Path) -> bool {
        !same_path(source, &self.root_path) && ROOT_ENTRIES.iter().any(|entry| source.join(entry).is_file() && !self.root_path.join(entry).is_file())
    }

    fn collect_units(&self) -> Vec<Unit> {
        let mut units = Vec::new();
        for source in &self.sources {
            if !same_path(source, &self.root_path) {
                for entry in ROOT_ENTRIES {
                    let from = source.join(entry);
                    if from.is_file() && !self.root_path.join(entry).is_file() {
                        units.push(Unit { from, to: self.root_path.join(entry), label: entry.to_string() });
                    }
                }
            }
            for entry in ENTRIES {
                let from = source.join(entry);
                let to = self.data_path.join(entry);
                if from.is_file() {
                    units.push(Unit { from, to, label: entry.to_string() });
                } else if let Ok(children) = std::fs::read_dir(&from) {
                    for child in children.flatten() {
                        let name = child.file_name();
                        units.push(Unit { from: child.path(), to: to.join(&name), label: Path::new(entry).join(&name).to_string_lossy().into_owned() });
                    }
                    if !has_entries(&from) {
                        delete_if_empty(&from);
                    }
                }
            }
        }
        units
    }

    /// Moves every entry, skipping ones whose target exists; a failed entry stays where it was.
    pub fn run(&self, mut progress: impl FnMut(Progress)) {
        let units = self.collect_units();
        if let Err(e) = std::fs::create_dir_all(&self.data_path) {
            log::error!("Failed to create {}: {e}", self.data_path.display());
        }
        for (done, unit) in units.iter().enumerate() {
            progress(Progress { done, total: units.len(), current: unit.label.clone() });
            if let Err(e) = move_unit(unit) {
                log::error!("Failed to migrate {}: {e}", unit.from.display());
            }
        }
        for source in &self.sources {
            for entry in ENTRIES {
                delete_if_empty(&source.join(entry));
            }
        }
        progress(Progress { done: units.len(), total: units.len(), current: String::new() });
    }
}

fn move_unit(unit: &Unit) -> std::io::Result<()> {
    if unit.to.exists() {
        log::warn!("Skipped {}: {} already exists.", unit.from.display(), unit.to.display());
        return Ok(());
    }
    if let Some(parent) = unit.to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if unit.from.is_file() {
        return std::fs::rename(&unit.from, &unit.to).or_else(|_| std::fs::copy(&unit.from, &unit.to).and_then(|_| std::fs::remove_file(&unit.from)));
    }
    if let Err(e) = std::fs::rename(&unit.from, &unit.to) {
        log::warn!("Rename failed for {}, copying instead: {e}", unit.from.display());
        copy_dir(&unit.from, &unit.to)?;
        std::fs::remove_dir_all(&unit.from)?;
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn has_entries(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

fn delete_if_empty(dir: &Path) {
    if dir.is_dir() && !has_entries(dir) {
        let _ = std::fs::remove_dir(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Package {
        _dir: tempfile::TempDir,
        root: PathBuf,
        bin: PathBuf,
        data: PathBuf,
    }

    impl Package {
        fn new() -> Package {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("UtauV");
            let bin = root.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            Package { data: root.join("Data"), root, bin, _dir: dir }
        }

        fn migration(&self) -> LegacyDataMigration {
            LegacyDataMigration::new(&self.data, &[self.bin.clone(), self.root.clone()], &self.root)
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn data_in_bin_moves_to_the_data_folder_and_prefs_to_the_root() {
        let package = Package::new();
        write(&package.bin.join("Singers").join("Teto").join("character.txt"), "name=Teto");
        write(&package.bin.join("prefs.json"), "{}");
        let migration = package.migration();
        assert!(migration.is_needed());

        migration.run(|_| {});

        assert!(package.data.join("Singers").join("Teto").join("character.txt").is_file());
        assert!(package.root.join("prefs.json").is_file());
        assert!(!package.bin.join("Singers").exists());
        assert!(!migration.is_needed());
    }

    #[test]
    fn an_existing_target_is_not_overwritten_and_its_source_stays() {
        let package = Package::new();
        write(&package.bin.join("Resamplers").join("moresampler.exe"), "old");
        write(&package.data.join("Resamplers").join("moresampler.exe"), "new");

        package.migration().run(|_| {});

        assert_eq!(std::fs::read_to_string(package.data.join("Resamplers").join("moresampler.exe")).unwrap(), "new");
        assert!(package.bin.join("Resamplers").join("moresampler.exe").is_file());
    }

    #[test]
    fn progress_ends_with_everything_done() {
        let package = Package::new();
        write(&package.bin.join("Templates").join("a.ustx"), "");
        write(&package.bin.join("Templates").join("b.ustx"), "");
        let mut reports = Vec::new();

        package.migration().run(|progress| reports.push(progress));

        assert_eq!(reports.len(), 3);
        assert_eq!(reports.last(), Some(&Progress { done: 2, total: 2, current: String::new() }));
    }

    #[test]
    fn nothing_to_move_needs_no_migration() {
        let package = Package::new();
        std::fs::create_dir_all(package.bin.join("Singers")).unwrap();

        assert!(!package.migration().is_needed());
    }
}
