//! .NET text and hashing behaviors the label files and cache keys depend on.

use std::path::Path;

/// `File.ReadLines`: \r\n, \r and \n end lines; a final line ending adds no empty line.
pub fn read_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split("\r\n").flat_map(|line| line.split(['\r', '\n'])).collect();
    if text.ends_with(['\r', '\n']) || text.is_empty() {
        lines.pop();
    }
    lines
}

/// .NET `string.Split()` without arguments: every whitespace character separates, empty parts kept.
pub fn split_whitespace_keep_empty(text: &str) -> Vec<&str> {
    text.split(char::is_whitespace).collect()
}

/// The text of a file decoded like a .NET `StreamReader`: a byte order mark wins over `encoding`.
pub fn read_text(path: &Path, encoding: &'static encoding_rs::Encoding) -> anyhow::Result<String> {
    let bytes = std::fs::read(path).map_err(|e| anyhow::anyhow!("Could not read {}: {e}", path.display()))?;
    Ok(encoding.decode(&bytes).0.into_owned())
}

/// The byte layout of .NET `BinaryWriter`, hashed with xxHash64 like the C# cache keys.
#[derive(Default)]
pub struct HashWriter {
    bytes: Vec<u8>,
}

impl HashWriter {
    /// `BinaryWriter.Write(string)`: a 7-bit encoded UTF-8 byte length, then the bytes.
    pub fn string(&mut self, value: &str) {
        let mut length = value.len() as u32;
        while length >= 0x80 {
            self.bytes.push((length as u8) | 0x80);
            length >>= 7;
        }
        self.bytes.push(length as u8);
        self.bytes.extend_from_slice(value.as_bytes());
    }

    pub fn i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn digest(&self) -> u64 {
        xxhash_rust::xxh64::xxh64(&self.bytes, 0)
    }
}

/// .NET `Math.Round(double)`: halves round to even.
pub fn round(value: f64) -> f64 {
    value.round_ties_even()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_split_on_every_line_ending() {
        assert_eq!(read_lines("a\r\nb\rc\n"), vec!["a", "b", "c"]);
        assert_eq!(read_lines("a\n\nb"), vec!["a", "", "b"]);
        assert!(read_lines("").is_empty());
    }

    #[test]
    fn hashed_strings_are_length_prefixed() {
        let mut a = HashWriter::default();
        a.string("ab");
        let mut b = HashWriter::default();
        b.string("a");
        b.string("b");
        assert_ne!(a.digest(), b.digest());
    }
}
