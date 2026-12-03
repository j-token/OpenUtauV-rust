//! Port of `DiffSinger/DiffSingerTake.cs`: the last accepted acoustic result of a phrase and its
//! disk-backed store. Take files use the C# `BinaryWriter` layout, so both apps share them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context};
use once_cell::sync::Lazy;
use openutau_core::util::path_manager::PathManager;
use openutau_core::util::preferences;
use openutau_render::RenderPhrase;
use parking_lot::Mutex;

/// One frame-aligned condition channel fed to the acoustic model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeCondition {
    pub name: String,
    pub values: Vec<f32>,
    /// 1 for per-frame scalars, or the speaker embedding width.
    pub values_per_frame: usize,
}

impl TakeCondition {
    pub fn new(name: &str, values: Vec<f32>, values_per_frame: usize) -> Self {
        TakeCondition { name: name.into(), values, values_per_frame }
    }
}

/// The exact conditioning a phrase was rendered with, its mel and the f0 the vocoder saw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffSingerTake {
    pub key: u64,
    pub total_frames: usize,
    pub bins: usize,
    pub frame_ms: f32,
    /// `total_frames * bins`, already converted to the vocoder's mel base.
    pub mel: Vec<f32>,
    /// Vocoder f0 in Hz, `total_frames` long.
    pub f0: Vec<f32>,
    pub conditions: Vec<TakeCondition>,
    pub acoustic_hash: u64,
    pub vocoder_hash: u64,
    /// File name of the wav this take's audio was written to.
    pub wav_file: Option<String>,
    /// .NET `DateTime.UtcNow.Ticks`.
    pub saved_utc_ticks: i64,
}

impl DiffSingerTake {
    pub fn is_compatible(
        &self,
        total_frames: usize,
        bins: usize,
        frame_ms: f32,
        current: &[TakeCondition],
        acoustic_hash: u64,
        vocoder_hash: u64,
    ) -> bool {
        self.acoustic_hash == acoustic_hash
            && self.vocoder_hash == vocoder_hash
            && self.total_frames == total_frames
            && self.bins == bins
            && (self.frame_ms - frame_ms).abs() <= 1e-3
            && self.mel.len() == total_frames * bins
            && self.f0.len() == total_frames
            && self.conditions.len() == current.len()
            && self.conditions.iter().zip(current).all(|(a, b)| {
                a.name == b.name && a.values_per_frame == b.values_per_frame && a.values.len() == b.values.len()
            })
    }
}

/// .NET `BinaryWriter` layout.
#[derive(Default)]
struct BinaryWriter(Vec<u8>);

impl BinaryWriter {
    fn string(&mut self, value: &str) {
        let mut length = value.len() as u32;
        while length >= 0x80 {
            self.0.push((length as u8) | 0x80);
            length >>= 7;
        }
        self.0.push(length as u8);
        self.0.extend_from_slice(value.as_bytes());
    }
    fn i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn i64(&mut self, value: i64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn f64(&mut self, value: f64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn bool(&mut self, value: bool) {
        self.0.push(value as u8);
    }
    fn floats(&mut self, values: &[f32]) {
        self.i32(values.len() as i32);
        values.iter().for_each(|&v| self.f32(v));
    }
}

struct BinaryReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl BinaryReader<'_> {
    fn take(&mut self, n: usize) -> anyhow::Result<&[u8]> {
        let end = self.offset.checked_add(n).filter(|&end| end <= self.bytes.len()).context("Unexpected end of take file")?;
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }
    fn array<const N: usize>(&mut self) -> anyhow::Result<[u8; N]> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn string(&mut self) -> anyhow::Result<String> {
        let mut length = 0u32;
        let mut shift = 0;
        loop {
            let byte = self.take(1)?[0];
            length |= ((byte & 0x7f) as u32) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 28 {
                bail!("Invalid string length");
            }
        }
        Ok(String::from_utf8(self.take(length as usize)?.to_vec())?)
    }
    fn i32(&mut self) -> anyhow::Result<i32> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    fn i64(&mut self) -> anyhow::Result<i64> {
        Ok(i64::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> anyhow::Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn f32(&mut self) -> anyhow::Result<f32> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    fn bool(&mut self) -> anyhow::Result<bool> {
        Ok(self.take(1)?[0] != 0)
    }
    fn floats(&mut self) -> anyhow::Result<Vec<f32>> {
        let length = self.i32()?;
        if !(0..=1 << 28).contains(&length) {
            bail!("Invalid take array length");
        }
        (0..length).map(|_| self.f32()).collect()
    }
}

const MAGIC: &str = "DSTAKE2";
const VERSION: i32 = 2;
const MEMORY_CAPACITY: usize = 8;
const FILE_PREFIX: &str = "ds-take-";
const FILE_SUFFIX: &str = ".take";

/// .NET ticks (100 ns) from 0001-01-01 to the Unix epoch.
const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

fn utc_now_ticks() -> i64 {
    let since_epoch = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH_TICKS + (since_epoch.as_nanos() / 100) as i64
}

pub fn serialize(take: &DiffSingerTake) -> Vec<u8> {
    let mut writer = BinaryWriter::default();
    writer.string(MAGIC);
    writer.i32(VERSION);
    writer.i32(take.total_frames as i32);
    writer.i32(take.bins as i32);
    writer.f32(take.frame_ms);
    writer.floats(&take.mel);
    writer.floats(&take.f0);
    writer.i32(take.conditions.len() as i32);
    for condition in &take.conditions {
        writer.string(&condition.name);
        writer.i32(condition.values_per_frame as i32);
        writer.floats(&condition.values);
    }
    writer.u64(take.acoustic_hash);
    writer.u64(take.vocoder_hash);
    writer.bool(take.wav_file.is_some());
    if let Some(wav_file) = &take.wav_file {
        writer.string(wav_file);
    }
    writer.i64(take.saved_utc_ticks);
    writer.0
}

pub fn deserialize(key: u64, bytes: &[u8]) -> anyhow::Result<DiffSingerTake> {
    let mut reader = BinaryReader { bytes, offset: 0 };
    if reader.string()? != MAGIC {
        bail!("Unexpected take header");
    }
    let version = reader.i32()?;
    if version != VERSION {
        bail!("Unsupported take version {version}");
    }
    let total_frames = reader.i32()?.max(0) as usize;
    let bins = reader.i32()?.max(0) as usize;
    let frame_ms = reader.f32()?;
    let mel = reader.floats()?;
    let f0 = reader.floats()?;
    let count = reader.i32()?.max(0);
    let mut conditions = Vec::new();
    for _ in 0..count {
        let name = reader.string()?;
        let values_per_frame = reader.i32()?.max(0) as usize;
        conditions.push(TakeCondition { name, values_per_frame, values: reader.floats()? });
    }
    let acoustic_hash = reader.u64()?;
    let vocoder_hash = reader.u64()?;
    let wav_file = if reader.bool()? { Some(reader.string()?) } else { None };
    let saved_utc_ticks = reader.i64()?;
    if mel.len() != total_frames * bins || f0.len() != total_frames {
        bail!("Take file is inconsistent");
    }
    Ok(DiffSingerTake { key, total_frames, bins, frame_ms, mel, f0, conditions, acoustic_hash, vocoder_hash, wav_file, saved_utc_ticks })
}

/// Structural identity of a phrase: who sings it, where it starts, with which sampler, and
/// exactly which phones at which times. Curves and expression values are absent, so a take
/// survives edits and reloads.
#[allow(clippy::too_many_arguments)]
pub fn compute_key(
    phrase: &RenderPhrase,
    singer_id: &str,
    track_no: i32,
    phrase_start_tick: i32,
    frame_ms: f32,
    bins: i32,
    depth: f64,
    steps: i32,
    xsy_variant: bool,
) -> u64 {
    let mut writer = BinaryWriter::default();
    writer.i32(VERSION);
    writer.string(singer_id);
    writer.i32(track_no);
    writer.i32(phrase_start_tick);
    writer.f32(frame_ms);
    writer.i32(bins);
    writer.f64(depth);
    writer.i32(steps);
    writer.bool(xsy_variant);
    writer.i32(phrase.phones.len() as i32);
    for phone in &phrase.phones {
        writer.string(&phone.phoneme);
        writer.f64(phone.position_ms - phrase.position_ms);
        writer.f64(phone.duration_ms);
    }
    xxhash_rust::xxh64::xxh64(&writer.0, 0)
}

/// Stable hash of the protected ranges clipped to the phrase; 0 when none overlaps it.
pub fn compute_preserve_hash(ranges: &[(i32, i32)], start_tick: i32, end_tick: i32) -> u64 {
    let mut sorted = ranges.to_vec();
    sorted.sort();
    let mut writer = BinaryWriter::default();
    let mut any = false;
    for (start, end) in sorted {
        let clipped_start = start.max(start_tick);
        let clipped_end = end.min(end_tick);
        if clipped_end <= clipped_start {
            continue;
        }
        writer.i32(clipped_start);
        writer.i32(clipped_end);
        any = true;
    }
    if any {
        xxhash_rust::xxh64::xxh64(&writer.0, 0)
    } else {
        0
    }
}

pub fn filename(key: u64) -> String {
    format!("{FILE_PREFIX}{key:016x}{FILE_SUFFIX}")
}

/// The take key of a take file name or path, ignoring its extension.
pub fn key_of_filename(filename_or_path: &str) -> Option<u64> {
    let stem = Path::new(filename_or_path).file_stem()?.to_str()?;
    u64::from_str_radix(stem.strip_prefix(FILE_PREFIX)?, 16).ok()
}

/// Disk-backed take store with a small in-memory recency cache.
pub struct TakeStore {
    dir: PathBuf,
    state: Mutex<StoreState>,
}

#[derive(Default)]
struct StoreState {
    /// Most recent first.
    memory: Vec<Arc<DiffSingerTake>>,
    cleaned_up: bool,
}

impl StoreState {
    fn remember(&mut self, take: Arc<DiffSingerTake>) {
        self.memory.retain(|t| t.key != take.key);
        self.memory.insert(0, take);
        self.memory.truncate(MEMORY_CAPACITY);
    }

    fn forget(&mut self, key: u64) {
        self.memory.retain(|t| t.key != key);
    }

    fn find(&self, key: u64) -> Option<Arc<DiffSingerTake>> {
        self.memory.iter().find(|t| t.key == key).cloned()
    }
}

static STORE: Lazy<TakeStore> = Lazy::new(|| TakeStore::new(PathManager::inst().cache_path.clone()));

/// The store in the app's cache folder.
pub fn store() -> &'static TakeStore {
    &STORE
}

impl TakeStore {
    pub fn new(dir: PathBuf) -> Self {
        TakeStore { dir, state: Mutex::new(StoreState::default()) }
    }

    fn path(&self, key: u64) -> PathBuf {
        self.dir.join(filename(key))
    }

    pub fn try_load(&self, key: u64) -> Option<Arc<DiffSingerTake>> {
        let mut state = self.state.lock();
        if let Some(take) = state.find(key) {
            state.remember(take.clone());
            return Some(take);
        }
        let take = Arc::new(self.load_from_disk(&mut state, key)?);
        state.remember(take.clone());
        Some(take)
    }

    /// Persists the take. While the take lock owns the render cache, the wav of the take it
    /// replaces is unreachable and deleted.
    pub fn save(&self, mut take: DiffSingerTake) {
        take.saved_utc_ticks = utc_now_ticks();
        let previous_wav = {
            let mut state = self.state.lock();
            let previous_wav = state.find(take.key).and_then(|t| t.wav_file.clone());
            if let Err(e) = self.write_to_disk(&take) {
                log::warn!("Failed to persist DiffSinger take: {e:#}");
                return;
            }
            let wav_file = take.wav_file.clone();
            state.remember(Arc::new(take));
            previous_wav.filter(|previous| Some(previous) != wav_file.as_ref())
        };
        if let Some(previous) = previous_wav.filter(|_| preferences::get().diff_singer_take_lock) {
            let path = self.dir.join(previous);
            if path.exists() {
                if let Err(e) = std::fs::remove_file(&path) {
                    log::debug!("Failed to delete superseded DiffSinger render: {e}");
                }
            }
        }
    }

    /// Drops the in-memory copy when a cache cleanup removes the backing file.
    pub fn delete_by_filename(&self, filename_or_path: &str) {
        if let Some(key) = key_of_filename(filename_or_path) {
            self.delete(key);
        }
    }

    pub fn delete(&self, key: u64) {
        self.state.lock().forget(key);
        self.remove_file(key);
    }

    /// Deletes the take only if the stored one still produced `observed_wav_file`.
    pub fn delete_if_matches(&self, key: u64, observed_wav_file: Option<&str>) {
        let mut state = self.state.lock();
        let take = match state.find(key) {
            Some(take) => take,
            None => match self.load_from_disk(&mut state, key) {
                Some(take) => Arc::new(take),
                None => return,
            },
        };
        if take.wav_file.as_deref() != observed_wav_file {
            return;
        }
        state.forget(key);
        self.remove_file(key);
    }

    fn remove_file(&self, key: u64) {
        let path = self.path(key);
        if path.exists() {
            if let Err(e) = std::fs::remove_file(&path) {
                log::warn!("Failed to delete DiffSinger take file: {e}");
            }
        }
    }

    /// Takes untouched for 30 days are removed once per session.
    fn cleanup_once(&self, state: &mut StoreState) {
        if state.cleaned_up {
            return;
        }
        state.cleaned_up = true;
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let cutoff = SystemTime::now() - Duration::from_secs(30 * 24 * 3600);
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(FILE_PREFIX) || !name.ends_with(FILE_SUFFIX) {
                continue;
            }
            if entry.metadata().and_then(|m| m.modified()).is_ok_and(|modified| modified < cutoff) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    fn load_from_disk(&self, state: &mut StoreState, key: u64) -> Option<DiffSingerTake> {
        self.cleanup_once(state);
        let path = self.path(key);
        let bytes = std::fs::read(&path).ok()?;
        match deserialize(key, &bytes) {
            Ok(take) => Some(take),
            Err(e) => {
                log::warn!("Failed to read DiffSinger take, discarding it: {e:#}");
                let _ = std::fs::remove_file(&path);
                None
            }
        }
    }

    fn write_to_disk(&self, take: &DiffSingerTake) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path(take.key);
        let mut temp = path.clone().into_os_string();
        temp.push(".tmp");
        std::fs::write(&temp, serialize(take))?;
        std::fs::rename(&temp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_take(key: u64, wav: Option<&str>) -> DiffSingerTake {
        DiffSingerTake {
            key,
            total_frames: 2,
            bins: 3,
            frame_ms: 11.61,
            mel: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0],
            f0: vec![440.0, 441.0],
            conditions: vec![TakeCondition::new("f0", vec![440.0, 441.0], 1), TakeCondition::new("spk_embed", vec![0.5; 4], 2)],
            acoustic_hash: 7,
            vocoder_hash: 9,
            wav_file: wav.map(String::from),
            saved_utc_ticks: 638_000_000_000_000_000,
        }
    }

    #[test]
    fn take_files_round_trip_in_the_csharp_layout() {
        let take = sample_take(0xabc, Some("ds-x.wav"));
        let bytes = serialize(&take);

        assert_eq!(&bytes[..8], b"\x07DSTAKE2");
        assert_eq!(&bytes[8..12], &2i32.to_le_bytes());
        assert_eq!(deserialize(0xabc, &bytes).unwrap(), take);
        assert!(deserialize(0xabc, &bytes[..bytes.len() - 1]).is_err());
        let inconsistent = DiffSingerTake { f0: vec![1.0], ..take };
        assert!(deserialize(0xabc, &serialize(&inconsistent)).is_err());
    }

    #[test]
    fn compatibility_needs_the_same_models_grid_and_condition_layout() {
        let take = sample_take(1, None);
        let current = take.conditions.clone();
        assert!(take.is_compatible(2, 3, 11.6105, &current, 7, 9));
        assert!(!take.is_compatible(2, 3, 11.61, &current, 8, 9));
        assert!(!take.is_compatible(3, 3, 11.61, &current, 7, 9));
        let mut renamed = current.clone();
        renamed[1].name = "gender".into();
        assert!(!take.is_compatible(2, 3, 11.61, &renamed, 7, 9));
    }

    #[test]
    fn preserve_hash_clips_to_the_phrase_and_ignores_order() {
        assert_eq!(compute_preserve_hash(&[], 0, 100), 0);
        assert_eq!(compute_preserve_hash(&[(200, 300)], 0, 100), 0);
        let a = compute_preserve_hash(&[(50, 80), (10, 20)], 0, 100);
        let b = compute_preserve_hash(&[(10, 20), (50, 80)], 0, 100);
        assert_eq!(a, b);
        assert_ne!(a, 0);
        assert_eq!(compute_preserve_hash(&[(-50, 20)], 0, 100), compute_preserve_hash(&[(0, 20)], 0, 100));
    }

    #[test]
    fn file_names_carry_the_key() {
        assert_eq!(filename(0x1f), "ds-take-000000000000001f.take");
        assert_eq!(key_of_filename("C:/cache/ds-take-000000000000001f.take"), Some(0x1f));
        assert_eq!(key_of_filename("ds-take-000000000000001f"), Some(0x1f));
        assert_eq!(key_of_filename("ds-0123.wav"), None);
    }

    #[test]
    fn store_saves_loads_and_deletes_only_matching_takes() {
        let dir = std::env::temp_dir().join(format!("openutau-ds-take-{}", std::process::id()));
        let store = TakeStore::new(dir.clone());
        store.save(sample_take(5, Some("a.wav")));
        assert!(dir.join(filename(5)).exists());

        let fresh = TakeStore::new(dir.clone());
        let loaded = fresh.try_load(5).unwrap();
        assert_eq!(loaded.wav_file.as_deref(), Some("a.wav"));
        assert_eq!(loaded.mel, sample_take(5, None).mel);

        fresh.delete_if_matches(5, Some("b.wav"));
        assert!(fresh.try_load(5).is_some());
        fresh.delete_if_matches(5, Some("a.wav"));
        assert!(fresh.try_load(5).is_none());
        assert!(!dir.join(filename(5)).exists());

        store.save(sample_take(6, None));
        store.delete_by_filename(&dir.join(filename(6)).to_string_lossy());
        assert!(store.try_load(6).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_memory_cache_keeps_the_most_recent_takes() {
        let mut state = StoreState::default();
        for key in 0..10 {
            state.remember(Arc::new(sample_take(key, None)));
        }
        assert_eq!(state.memory.len(), MEMORY_CAPACITY);
        assert!(state.find(0).is_none());
        assert!(state.find(9).is_some());
    }
}
