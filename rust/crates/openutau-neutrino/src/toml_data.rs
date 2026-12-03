//! C# `Util/TomlData.cs`: a line-based reader of the TOML subset NEUTRINO's info.toml uses.
//! Sections and keys compare case-insensitively; root keys are in the section "".

use std::fmt;
use std::path::Path;

use once_cell::sync::Lazy;
use regex::Regex;

static FLOAT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$").unwrap());

#[derive(Clone, Debug, PartialEq)]
pub enum TomlValue {
    String(String),
    Bool(bool),
    Integer(i64),
    Float(f64),
    Array(Vec<TomlValue>),
}

/// The .NET `ToString` of the boxed value.
impl fmt::Display for TomlValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TomlValue::String(s) => f.write_str(s),
            TomlValue::Bool(b) => f.write_str(if *b { "True" } else { "False" }),
            TomlValue::Integer(i) => write!(f, "{i}"),
            TomlValue::Float(v) => write!(f, "{v}"),
            TomlValue::Array(_) => f.write_str("System.Object[]"),
        }
    }
}

type Entries = Vec<(String, TomlValue)>;

#[derive(Clone, Debug, Default)]
pub struct TomlData {
    sections: Vec<(String, Entries)>,
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_uppercase() == b.to_uppercase()
}

/// The index of the first `delimiter` outside quotes, a backslash escaping in double quotes.
fn find_unquoted(line: &str, delimiter: char) -> Option<usize> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for (i, c) in line.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if c == '\\' && in_double {
            escape = true;
            continue;
        }
        if c == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if c == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if c == delimiter && !in_double && !in_single {
            return Some(i);
        }
    }
    None
}

fn is_float(text: &str) -> bool {
    let lower = text.to_lowercase();
    FLOAT.is_match(text) || matches!(lower.as_str(), "infinity" | "+infinity" | "-infinity" | "nan" | "∞" | "-∞")
}

fn parse_float(text: &str) -> Option<f64> {
    if !is_float(text) {
        return None;
    }
    match text.to_lowercase().as_str() {
        "∞" => Some(f64::INFINITY),
        "-∞" => Some(f64::NEG_INFINITY),
        lower => lower.parse().ok(),
    }
}

fn unquote(text: &str) -> anyhow::Result<String> {
    let inner = text.get(1..text.len().saturating_sub(1)).filter(|_| text.len() >= 2);
    inner.map(String::from).ok_or_else(|| anyhow::anyhow!("Index and length must refer to a location within the string."))
}

/// `ParseValue`: quoted strings, arrays, booleans, integers and floats; anything else stays text.
fn parse_value(text: &str) -> anyhow::Result<TomlValue> {
    if text.trim().is_empty() {
        return Ok(TomlValue::String(String::new()));
    }
    if (text.starts_with('"') && text.ends_with('"')) || (text.starts_with('\'') && text.ends_with('\'')) {
        return Ok(TomlValue::String(unquote(text)?));
    }
    if text.starts_with('[') && text.ends_with(']') {
        return parse_array(&unquote(text)?);
    }
    if text.eq_ignore_ascii_case("true") {
        return Ok(TomlValue::Bool(true));
    }
    if text.eq_ignore_ascii_case("false") {
        return Ok(TomlValue::Bool(false));
    }
    if let Ok(integer) = text.parse::<i64>() {
        return Ok(TomlValue::Integer(integer));
    }
    if let Some(float) = parse_float(text) {
        return Ok(TomlValue::Float(float));
    }
    Ok(TomlValue::String(text.to_string()))
}

/// `ParseArray`: comma-separated values outside quotes; nested brackets are not tracked.
fn parse_array(text: &str) -> anyhow::Result<TomlValue> {
    let mut values = Vec::new();
    if text.trim().is_empty() {
        return Ok(TomlValue::Array(values));
    }
    let mut item = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for c in text.chars() {
        if escape {
            item.push(c);
            escape = false;
            continue;
        }
        if c == '\\' && in_double {
            item.push(c);
            escape = true;
            continue;
        }
        if c == '"' && !in_single {
            in_double = !in_double;
        } else if c == '\'' && !in_double {
            in_single = !in_single;
        } else if c == ',' && !in_double && !in_single {
            values.push(parse_value(item.trim())?);
            item.clear();
            continue;
        }
        item.push(c);
    }
    if !item.is_empty() {
        values.push(parse_value(item.trim())?);
    }
    Ok(TomlValue::Array(values))
}

impl TomlData {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = openutau_hts::util::read_text(path, encoding_rs::UTF_8)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Self::parse(&text, &name)
    }

    pub fn parse(text: &str, file_name: &str) -> anyhow::Result<Self> {
        let mut data = TomlData { sections: vec![(String::new(), Vec::new())] };
        let mut current = 0;
        for (number, raw) in openutau_hts::util::read_lines(text).into_iter().enumerate() {
            let line_number = number + 1;
            let line = find_unquoted(raw, '#').map_or(raw, |i| &raw[..i]).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with("[[") && line.ends_with("]]") {
                anyhow::bail!("Array of tables is not supported: {file_name}:{line_number}");
            }
            if line.starts_with('[') && line.ends_with(']') {
                let name = unquote(line)?.trim().to_string();
                anyhow::ensure!(!name.is_empty(), "Section name is empty: {file_name}:{line_number}");
                current = match data.sections.iter().position(|(n, _)| same(n, &name)) {
                    Some(index) => index,
                    None => {
                        data.sections.push((name, Vec::new()));
                        data.sections.len() - 1
                    }
                };
                continue;
            }
            let Some(separator) = find_unquoted(line, '=') else {
                anyhow::bail!("Invalid TOML key/value line: {file_name}:{line_number}");
            };
            let key = line[..separator].trim();
            anyhow::ensure!(!key.is_empty(), "Key name is empty: {file_name}:{line_number}");
            let value = parse_value(line[separator + 1..].trim())?;
            let entries = &mut data.sections[current].1;
            match entries.iter_mut().find(|(k, _)| same(k, key)) {
                Some(entry) => entry.1 = value,
                None => entries.push((key.to_string(), value)),
            }
        }
        Ok(data)
    }

    pub fn section_names(&self) -> Vec<&str> {
        self.sections.iter().map(|(n, _)| n.as_str()).collect()
    }

    pub fn section(&self, section: &str) -> Option<&[(String, TomlValue)]> {
        self.sections.iter().find(|(n, _)| same(n, section)).map(|(_, e)| e.as_slice())
    }

    pub fn value(&self, section: &str, key: &str) -> Option<&TomlValue> {
        self.section(section)?.iter().find(|(k, _)| same(k, key)).map(|(_, v)| v)
    }

    /// Every entry as (section, key, value).
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str, &TomlValue)> {
        self.sections.iter().flat_map(|(s, entries)| entries.iter().map(move |(k, v)| (s.as_str(), k.as_str(), v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "# NEUTRINO model\nversion = \"3.2.2\" # comment\n\n[Acoustic]\nVersion = '2.7.0'\nname = \"a # b\"\nrate = 48000\nscale = 0.5\nexp = 1e3\nflag = TRUE\nlist = [1, \"x,y\", 'z']\nempty =\nraw = 2024-01-01\n";

    #[test]
    fn values_are_typed_like_csharp() {
        let data = TomlData::parse(INFO, "info.toml").unwrap();

        assert_eq!(data.value("", "version"), Some(&TomlValue::String("3.2.2".into())));
        assert_eq!(data.value("acoustic", "VERSION").unwrap().to_string(), "2.7.0");
        assert_eq!(data.value("acoustic", "name"), Some(&TomlValue::String("a # b".into())));
        assert_eq!(data.value("acoustic", "rate"), Some(&TomlValue::Integer(48000)));
        assert_eq!(data.value("acoustic", "scale"), Some(&TomlValue::Float(0.5)));
        assert_eq!(data.value("acoustic", "exp"), Some(&TomlValue::Float(1000.0)));
        assert_eq!(data.value("acoustic", "flag").unwrap().to_string(), "True");
        assert_eq!(
            data.value("acoustic", "list"),
            Some(&TomlValue::Array(vec![TomlValue::Integer(1), TomlValue::String("x,y".into()), TomlValue::String("z".into())]))
        );
        assert_eq!(data.value("acoustic", "empty"), Some(&TomlValue::String(String::new())));
        assert_eq!(data.value("acoustic", "raw"), Some(&TomlValue::String("2024-01-01".into())));
        assert_eq!(data.section_names(), vec!["", "Acoustic"]);
        assert_eq!(data.entries().count(), 10);
    }

    #[test]
    fn later_keys_overwrite_and_sections_merge() {
        let data = TomlData::parse("[a]\nx = 1\n[b]\n[A]\nX = 2\n", "t.toml").unwrap();

        assert_eq!(data.section("a").unwrap(), &[("x".to_string(), TomlValue::Integer(2))]);
        assert!(data.section("c").is_none());
    }

    #[test]
    fn malformed_lines_fail_with_the_line_number() {
        assert_eq!(TomlData::parse("[[x]]\n", "t.toml").unwrap_err().to_string(), "Array of tables is not supported: t.toml:1");
        assert_eq!(TomlData::parse("a = 1\n[ ]\n", "t.toml").unwrap_err().to_string(), "Section name is empty: t.toml:2");
        assert_eq!(TomlData::parse("novalue\n", "t.toml").unwrap_err().to_string(), "Invalid TOML key/value line: t.toml:1");
        assert_eq!(TomlData::parse(" = 1\n", "t.toml").unwrap_err().to_string(), "Key name is empty: t.toml:1");
    }
}
