//! `VoicebankFingerprint.cs`: a hash of the names, sizes and modification times of a
//! voicebank's files, to tell whether a voicebank changed on disk.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use xxhash_rust::xxh64::xxh64;

const SKIPPED_EXTENSIONS: [&str; 2] = [".wav", ".frq"];
/// .NET ticks (100 ns since 0001-01-01) at the Unix epoch.
const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

struct Entry {
    path: String,
    length: i64,
    ticks: i64,
}

/// `None` when `location` is neither a file nor a folder, or cannot be read.
pub fn compute(location: &Path) -> Option<String> {
    if location.as_os_str().is_empty() {
        return None;
    }
    match try_compute(location) {
        Ok(fingerprint) => fingerprint,
        Err(e) => {
            log::error!("Failed to compute voicebank fingerprint for {}: {e}", location.display());
            None
        }
    }
}

fn try_compute(location: &Path) -> std::io::Result<Option<String>> {
    let mut entries = Vec::new();
    if location.is_file() {
        let name = location.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        entries.push(entry(location, name)?);
    } else if location.is_dir() {
        collect(location, location, &mut entries)?;
    } else {
        return Ok(None);
    }
    entries.sort_by(|a, b| a.path.encode_utf16().cmp(b.path.encode_utf16()));
    let mut bytes = (entries.len() as i32).to_le_bytes().to_vec();
    for entry in &entries {
        write_string(&mut bytes, &entry.path);
        bytes.extend(entry.length.to_le_bytes());
        bytes.extend(entry.ticks.to_le_bytes());
    }
    Ok(Some(format!("{:016x}", xxh64(&bytes, 0))))
}

fn collect(root: &Path, dir: &Path, entries: &mut Vec<Entry>) -> std::io::Result<()> {
    for item in std::fs::read_dir(dir)? {
        let path = item?.path();
        if path.is_dir() {
            collect(root, &path, entries)?;
        } else if path.is_file() {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let extension = name.rfind('.').map(|i| &name[i..]).unwrap_or("");
            if SKIPPED_EXTENSIONS.iter().any(|skipped| skipped.eq_ignore_ascii_case(extension)) {
                continue;
            }
            let relative = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            entries.push(entry(&path, relative)?);
        }
    }
    Ok(())
}

fn entry(file: &Path, path: String) -> std::io::Result<Entry> {
    let metadata = std::fs::metadata(file)?;
    Ok(Entry { path, length: metadata.len() as i64, ticks: to_ticks(metadata.modified()?) })
}

fn to_ticks(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => UNIX_EPOCH_TICKS + (after.as_nanos() / 100) as i64,
        Err(e) => UNIX_EPOCH_TICKS - (e.duration().as_nanos() / 100) as i64,
    }
}

/// `BinaryWriter.Write(string)`: a 7-bit encoded byte length, then UTF-8.
fn write_string(bytes: &mut Vec<u8>, text: &str) {
    let mut length = text.len() as u32;
    while length >= 0x80 {
        bytes.push((length as u8) | 0x80);
        length >>= 7;
    }
    bytes.push(length as u8);
    bytes.extend(text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn write(path: &Path, content: &str, seconds: u64) {
        std::fs::write(path, content).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
    }

    #[test]
    fn ticks_count_from_year_one() {
        assert_eq!(to_ticks(UNIX_EPOCH), 621_355_968_000_000_000);
        assert_eq!(to_ticks(UNIX_EPOCH + Duration::from_micros(1)), 621_355_968_000_000_010);
    }

    #[test]
    fn hashes_relative_paths_sizes_and_times() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        write(&dir.path().join("character.txt"), "name=a", 1_000);
        write(&dir.path().join("sub").join("oto.ini"), "a.wav=a,0,0,0,0,0", 2_000);

        let mut bytes = 2i32.to_le_bytes().to_vec();
        for (path, length, seconds) in [("character.txt", 6i64, 1_000i64), ("sub/oto.ini", 17, 2_000)] {
            write_string(&mut bytes, path);
            bytes.extend(length.to_le_bytes());
            bytes.extend((UNIX_EPOCH_TICKS + seconds * 10_000_000).to_le_bytes());
        }

        assert_eq!(compute(dir.path()), Some(format!("{:016x}", xxh64(&bytes, 0))));
    }

    #[test]
    fn samples_do_not_change_it_but_other_files_do() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("character.txt"), "name=a", 1_000);
        let before = compute(dir.path()).unwrap();

        write(&dir.path().join("a.WAV"), "RIFF", 1_000);
        write(&dir.path().join("a_wav.frq"), "FREQ", 1_000);
        assert_eq!(compute(dir.path()).unwrap(), before);

        write(&dir.path().join("character.txt"), "name=b", 1_001);
        assert_ne!(compute(dir.path()).unwrap(), before);
    }

    #[test]
    fn missing_location_has_none() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(compute(&dir.path().join("missing")), None);
        assert_eq!(compute(Path::new("")), None);
    }
}
