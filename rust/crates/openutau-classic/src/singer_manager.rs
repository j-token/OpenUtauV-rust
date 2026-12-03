use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use openutau_core::ustx::{localized_name, Singer, SingerRef, UProject, USingerType};
use openutau_core::util::path_manager::PathManager;
use openutau_core::util::preferences;
use parking_lot::{Mutex, RwLock};

use crate::classic_singer::{ClassicSinger, ReloadScheduler};
use crate::text;
use crate::voicebank::Voicebank;
use crate::voicebank_fingerprint;
use crate::voicebank_loader::VoicebankLoader;

/// Builds the singer for a voicebank found by the classic loader (C# `ClassicSingerLoader.AdjustSingerType`).
/// ENUNU, DiffSinger and VOICEVOX crates register one for their singer type.
pub type VoicebankSingerFactory = Arc<dyn Fn(Voicebank) -> SingerRef + Send + Sync>;

/// Finds singers that are not character.txt voicebanks, e.g. Vogen packages.
pub trait SingerLoader: Send + Sync {
    fn find_all_singers(&self, singers_paths: &[PathBuf]) -> Vec<SingerRef>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum SingerManagerEvent {
    Reloading(String),
    /// The UI should treat this like the C# `OtoChangedNotification(external: true)`.
    Reloaded(String),
    /// Singers sharing an id: only the first is used.
    DuplicateSingers { id: String, used_location: String, ignored_locations: Vec<String> },
}

pub type SingerManagerListener = Arc<dyn Fn(SingerManagerEvent) + Send + Sync>;

#[derive(Default)]
struct Registry {
    factories: HashMap<USingerType, VoicebankSingerFactory>,
    loaders: Vec<Arc<dyn SingerLoader>>,
    listener: Option<SingerManagerListener>,
}

pub struct SingerManager {
    singers: RwLock<HashMap<String, SingerRef>>,
    singer_groups: RwLock<HashMap<USingerType, Vec<SingerRef>>>,
    registry: RwLock<Registry>,
    reload_queue: Mutex<Vec<SingerRef>>,
    reload_generation: Arc<AtomicU64>,
    singers_used: Mutex<Vec<SingerRef>>,
    /// Old singer to the singer that replaced it, kept while the old one is alive.
    replacements: Mutex<Vec<(Weak<dyn Singer>, SingerRef)>>,
}

/// Reuses the previous singer at `location` when its files have not changed.
fn try_reuse(by_location: &HashMap<String, SingerRef>, location: &Path) -> Option<SingerRef> {
    let existing = by_location.get(&location.to_string_lossy().to_lowercase())?;
    let previous = existing.fingerprint();
    if !existing.found() || previous.is_empty() {
        return None;
    }
    (voicebank_fingerprint::compute(location)? == previous).then(|| existing.clone())
}

static INSTANCE: Lazy<SingerManager> = Lazy::new(SingerManager::new);

const RELOAD_DEBOUNCE: Duration = Duration::from_millis(200);
const RELOAD_RETRIES: usize = 5;

impl SingerManager {
    fn new() -> SingerManager {
        SingerManager {
            singers: RwLock::new(HashMap::new()),
            singer_groups: RwLock::new(HashMap::new()),
            registry: RwLock::new(Registry::default()),
            reload_queue: Mutex::new(Vec::new()),
            reload_generation: Arc::new(AtomicU64::new(0)),
            singers_used: Mutex::new(Vec::new()),
            replacements: Mutex::new(Vec::new()),
        }
    }

    pub fn inst() -> &'static SingerManager {
        &INSTANCE
    }

    pub fn register_voicebank_factory(&self, singer_type: USingerType, factory: VoicebankSingerFactory) {
        self.registry.write().factories.insert(singer_type, factory);
    }

    pub fn register_loader(&self, loader: Arc<dyn SingerLoader>) {
        self.registry.write().loaders.push(loader);
    }

    pub fn set_listener(&self, listener: Option<SingerManagerListener>) {
        self.registry.write().listener = listener;
    }

    fn notify(&self, event: SingerManagerEvent) {
        let listener = self.registry.read().listener.clone();
        if let Some(listener) = listener {
            listener(event);
        }
    }

    pub fn initialize(&'static self) {
        self.search_all_singers();
    }

    pub fn singers(&self) -> HashMap<String, SingerRef> {
        self.singers.read().clone()
    }

    pub fn singer_groups(&self) -> HashMap<USingerType, Vec<SingerRef>> {
        self.singer_groups.read().clone()
    }

    /// Singers whose files are unchanged since the last search (same fingerprint) are kept as they
    /// are. A singer replaced by a changed one under the same id is remembered as outdated.
    pub fn search_all_singers(&'static self) {
        log::info!("Searching singers.");
        let path_manager = PathManager::inst();
        let _ = std::fs::create_dir_all(path_manager.singers_path());
        let started = Instant::now();
        let singers_paths = path_manager.singers_paths();
        let previous = self.singers();
        let mut by_location: HashMap<String, SingerRef> = HashMap::new();
        for singer in previous.values() {
            let location = singer.location();
            if !location.is_empty() {
                by_location.entry(location.to_lowercase()).or_insert_with(|| singer.clone());
            }
        }
        let (mut found, reused) = self.find_classic_singers(&singers_paths, &by_location);
        let loaders = self.registry.read().loaders.clone();
        for loader in loaders {
            for singer in loader.find_all_singers(&singers_paths) {
                let location = singer.location();
                singer.set_fingerprint(&voicebank_fingerprint::compute(Path::new(&location)).unwrap_or_default());
                found.push(singer);
            }
        }

        let mut singers: Vec<SingerRef> = Vec::new();
        let mut by_id: HashMap<String, SingerRef> = HashMap::new();
        for singer in &found {
            let id = singer.id();
            if !by_id.contains_key(&id) {
                if let Some(old) = previous.get(&id).filter(|old| !Arc::ptr_eq(old, singer)) {
                    self.mark_replaced(old, singer);
                }
                by_id.insert(id, singer.clone());
                singers.push(singer.clone());
            }
        }
        let language = preferences::get().sorting_order.clone().unwrap_or_default();
        let mut groups: HashMap<USingerType, Vec<SingerRef>> = HashMap::new();
        for singer in &singers {
            groups.entry(singer.singer_type()).or_default().push(singer.clone());
        }
        // Ordinal order: the culture-aware collation of the C# `LocalizedOrderBy` is not available.
        for group in groups.values_mut() {
            group.sort_by_cached_key(|s| localized_name(s.as_ref(), &language));
        }
        *self.singers.write() = by_id;
        *self.singer_groups.write() = groups;
        log::info!("Search all singers: {:?} ({reused} unchanged, {} loaded)", started.elapsed(), found.len() - reused);

        let mut duplicates: Vec<(String, Vec<&SingerRef>)> = Vec::new();
        for singer in &found {
            let id = singer.id();
            match duplicates.iter_mut().find(|(i, _)| *i == id) {
                Some((_, list)) => list.push(singer),
                None => duplicates.push((id, vec![singer])),
            }
        }
        for (id, list) in duplicates.into_iter().filter(|(_, l)| l.len() > 1) {
            self.notify(SingerManagerEvent::DuplicateSingers {
                id,
                used_location: list[0].location(),
                ignored_locations: list[1..].iter().map(|s| s.location()).collect(),
            });
        }
    }

    /// C# `ClassicSingerLoader.FindAllSingerFiles` and `LoadSinger`. Types without a registered
    /// factory load as classic singers. Also returns how many singers were reused.
    fn find_classic_singers(&'static self, singers_paths: &[PathBuf], by_location: &HashMap<String, SingerRef>) -> (Vec<SingerRef>, usize) {
        let factories = self.registry.read().factories.clone();
        let scheduler: ReloadScheduler = Arc::new(|singer| SingerManager::inst().schedule_reload(singer));
        let mut singers = Vec::new();
        let mut reused = 0;
        for path in singers_paths {
            let loader = VoicebankLoader::new(path);
            for file in loader.find_character_files() {
                let location = text::dir_of(&file);
                if let Some(existing) = try_reuse(by_location, &location) {
                    singers.push(existing);
                    reused += 1;
                    continue;
                }
                let Some(voicebank) = loader.load_info_at(&file) else {
                    continue;
                };
                let singer = match factories.get(&voicebank.singer_type) {
                    Some(factory) => factory(voicebank),
                    None => {
                        let classic = ClassicSinger::new(voicebank);
                        classic.set_reload_scheduler(Some(scheduler.clone()));
                        classic as SingerRef
                    }
                };
                singer.set_fingerprint(&voicebank_fingerprint::compute(&location).unwrap_or_default());
                singers.push(singer);
            }
        }
        (singers, reused)
    }

    fn mark_replaced(&self, existing: &SingerRef, candidate: &SingerRef) {
        if !existing.found() || !candidate.found() || existing.fingerprint().is_empty() || candidate.fingerprint().is_empty() {
            return;
        }
        let mut replacements = self.replacements.lock();
        replacements.retain(|(old, _)| old.strong_count() > 0 && !std::ptr::addr_eq(old.as_ptr(), Arc::as_ptr(existing)));
        replacements.push((Arc::downgrade(existing), candidate.clone()));
    }

    /// C# `USinger.IsOutdated`: a newer version of `singer` was found by a later search.
    pub fn is_outdated(&self, singer: &SingerRef) -> bool {
        singer.found() && self.get_replacement(singer).is_some_and(|latest| latest.found())
    }

    pub fn get_replacement(&self, singer: &SingerRef) -> Option<SingerRef> {
        let replacements = self.replacements.lock();
        replacements.iter().find(|(old, _)| std::ptr::addr_eq(old.as_ptr(), Arc::as_ptr(singer))).map(|(_, latest)| latest.clone())
    }

    /// C# `USinger.GetLatestVersion`.
    pub fn latest_version(&self, singer: &SingerRef) -> SingerRef {
        self.get_replacement(singer).unwrap_or_else(|| singer.clone())
    }

    pub fn get_singer(&self, name: &str) -> Option<SingerRef> {
        log::info!("Attach singer to track: {name}");
        let name = name.replace("%VOICE%", "");
        self.singers.read().get(&name).cloned()
    }

    /// Reloads `singer` 200 ms after the last scheduled reload, batching bursts of file events.
    pub fn schedule_reload(&'static self, singer: SingerRef) {
        self.reload_queue.lock().push(singer);
        let generation = self.reload_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let current = self.reload_generation.clone();
        std::thread::spawn(move || {
            std::thread::sleep(RELOAD_DEBOUNCE);
            if current.load(Ordering::SeqCst) == generation {
                SingerManager::inst().refresh();
            }
        });
    }

    fn refresh(&self) {
        let queued: Vec<SingerRef> = std::mem::take(&mut *self.reload_queue.lock());
        let mut seen = HashSet::new();
        for singer in queued {
            let id = singer.id();
            if !seen.insert(id.clone()) {
                continue;
            }
            log::info!("Reloading {id}");
            self.notify(SingerManagerEvent::Reloading(id.clone()));
            for attempt in 1..=RELOAD_RETRIES {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| singer.reload()));
                if result.is_ok() {
                    break;
                }
                if attempt == RELOAD_RETRIES {
                    log::error!("Failed to reload {id}");
                } else {
                    log::error!("Retrying reload {id}");
                    std::thread::sleep(RELOAD_DEBOUNCE);
                }
            }
            log::info!("Reloaded {id}");
            self.notify(SingerManagerEvent::Reloaded(id));
        }
    }

    /// Frees the memory of singers no track uses any more. Call from the UI thread.
    pub fn release_singers_not_in_use(&self, project: &UProject) {
        let mut in_use: Vec<SingerRef> = Vec::new();
        for track in &project.tracks {
            if let Some(singer) = track.singer_ref.as_ref().filter(|s| s.found()) {
                if !in_use.iter().any(|s| s.id() == singer.id()) {
                    in_use.push(singer.clone());
                }
            }
        }
        let mut used = self.singers_used.lock();
        for singer in used.iter() {
            if !in_use.iter().any(|s| s.id() == singer.id()) {
                singer.free_memory();
            }
        }
        *used = in_use;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::any::Any;

    struct TestSinger {
        found: bool,
        fingerprint: Mutex<String>,
    }

    impl Singer for TestSinger {
        fn id(&self) -> String {
            "test".into()
        }
        fn name(&self) -> String {
            "test".into()
        }
        fn singer_type(&self) -> USingerType {
            USingerType::Classic
        }
        fn found(&self) -> bool {
            self.found
        }
        fn loaded(&self) -> bool {
            true
        }
        fn fingerprint(&self) -> String {
            self.fingerprint.lock().clone()
        }
        fn set_fingerprint(&self, fingerprint: &str) {
            *self.fingerprint.lock() = fingerprint.into();
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    fn singer(found: bool, fingerprint: &str) -> SingerRef {
        Arc::new(TestSinger { found, fingerprint: Mutex::new(fingerprint.into()) })
    }

    #[test]
    fn a_replaced_singer_is_outdated() {
        let manager = SingerManager::new();
        let old = singer(true, "1");
        let new = singer(true, "2");

        manager.mark_replaced(&old, &new);

        assert!(manager.is_outdated(&old));
        assert!(Arc::ptr_eq(&manager.latest_version(&old), &new));
        assert!(!manager.is_outdated(&new));
        assert!(Arc::ptr_eq(&manager.latest_version(&new), &new));
    }

    #[test]
    fn singers_without_fingerprints_are_not_replaced() {
        let manager = SingerManager::new();
        let old = singer(true, "");
        let missing = singer(false, "1");
        let new = singer(true, "2");

        manager.mark_replaced(&old, &new);
        manager.mark_replaced(&missing, &new);

        assert!(manager.get_replacement(&old).is_none());
        assert!(manager.get_replacement(&missing).is_none());
        assert!(!manager.is_outdated(&missing));
    }

    #[test]
    fn a_later_replacement_overrides_and_dropped_singers_are_forgotten() {
        let manager = SingerManager::new();
        let old = singer(true, "1");
        let dropped = singer(true, "1");
        let (second, third) = (singer(true, "2"), singer(true, "3"));
        manager.mark_replaced(&dropped, &second);
        drop(dropped);

        manager.mark_replaced(&old, &second);
        manager.mark_replaced(&old, &third);

        assert!(Arc::ptr_eq(&manager.latest_version(&old), &third));
        assert_eq!(manager.replacements.lock().len(), 1);
    }

    #[test]
    fn unchanged_voicebanks_are_reused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("character.txt"), "name=a\n").unwrap();
        let existing = singer(true, &voicebank_fingerprint::compute(dir.path()).unwrap());
        let by_location = HashMap::from([(dir.path().to_string_lossy().to_lowercase(), existing.clone())]);

        assert!(Arc::ptr_eq(&try_reuse(&by_location, dir.path()).unwrap(), &existing));

        std::fs::write(dir.path().join("oto.ini"), "a.wav=a,0,0,0,0,0\n").unwrap();
        assert!(try_reuse(&by_location, dir.path()).is_none());
        existing.set_fingerprint("");
        assert!(try_reuse(&by_location, dir.path()).is_none());
    }
}
