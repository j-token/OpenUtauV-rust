//! `NeutrinoSinger`: a NEUTRINO model folder, its phonemes taken from the installation's
//! dictionary.

use std::any::Any;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use openutau_classic::{text, Voicebank};
use openutau_core::ustx::{Singer, SingerRef, TextEncoding, UOto, USingerType, USubbank};
use openutau_hts::util::{read_lines, read_text, split_whitespace_keep_empty, HashWriter};
use parking_lot::RwLock;

use crate::toml_data::TomlData;
use crate::utils::{self, CONF_FILE, TABLE_FILE};

#[derive(Default)]
struct LoadedState {
    errors: Vec<String>,
    subbanks: Vec<Arc<USubbank>>,
    otos: Vec<Arc<UOto>>,
    phonemes: IndexSet<String>,
    table: IndexMap<String, Vec<String>>,
    avatar_data: Option<Arc<Vec<u8>>>,
    voicebank_name_hash: u64,
    singer_version: String,
}

pub struct NeutrinoSinger {
    voicebank: RwLock<Voicebank>,
    state: RwLock<LoadedState>,
    loaded: AtomicBool,
}

/// The version in info.toml: `[acoustic] version`, overridden by a root `version`.
pub fn info_version(info: &TomlData) -> String {
    let mut version = String::new();
    if let Some(value) = info.value("acoustic", "version") {
        version = value.to_string();
    }
    if let Some(value) = info.value("", "version") {
        version = value.to_string();
    }
    version
}

/// The lyric table of the installation: lines with `#` are skipped.
fn load_table(text: &str, table: &mut IndexMap<String, Vec<String>>, phonemes: &mut IndexSet<String>) {
    for line in read_lines(text) {
        if line.contains('#') {
            continue;
        }
        let parts = split_whitespace_keep_empty(line.trim());
        let symbols: Vec<String> = parts[1..].iter().map(|s| s.to_string()).collect();
        phonemes.extend(symbols.iter().cloned());
        table.insert(parts[0].to_string(), symbols);
    }
}

fn load_conf(text: &str, phonemes: &mut IndexSet<String>) {
    for line in read_lines(text) {
        if let Some(value) = line.contains('=').then(|| line.split('=').nth(1).unwrap_or_default()) {
            phonemes.extend(value.trim_matches('"').split(',').map(String::from));
        }
    }
}

impl NeutrinoSinger {
    pub fn new(voicebank: Voicebank) -> Arc<Self> {
        Arc::new(Self { voicebank: RwLock::new(voicebank), state: RwLock::default(), loaded: AtomicBool::new(false) })
    }

    pub fn create(voicebank: Voicebank) -> SingerRef {
        Self::new(voicebank)
    }

    pub fn location_path(&self) -> PathBuf {
        self.voicebank.read().dir()
    }

    pub fn singer_version(&self) -> String {
        self.state.read().singer_version.clone()
    }

    pub fn voicebank_name_hash(&self) -> u64 {
        self.state.read().voicebank_name_hash
    }

    fn resolve(&self, file: &Option<String>) -> Option<PathBuf> {
        file.as_ref().map(|f| self.location_path().join(f))
    }

    fn avatar_path(&self) -> Option<PathBuf> {
        let image = self.voicebank.read().image.clone();
        self.resolve(&image)
    }

    fn portrait_path(&self) -> Option<PathBuf> {
        let portrait = self.voicebank.read().portrait.clone();
        self.resolve(&portrait)
    }

    fn load_info(&self, state: &mut LoadedState) {
        state.singer_version.clear();
        let info_path = self.location_path().join("info.toml");
        if !info_path.is_file() {
            state.errors.push(format!("info.toml not found at {}", info_path.display()));
            return;
        }
        match TomlData::load(&info_path) {
            Ok(info) => state.singer_version = info_version(&info),
            Err(e) => {
                state.errors.push(format!("Failed to load info.toml: {e}"));
                log::error!("Failed to load info.toml for {}: {e:#}", self.name());
            }
        }
    }

    fn load_subbanks(&self, state: &mut LoadedState) {
        let voicebank = self.voicebank.read();
        let subbanks = &voicebank.subbanks;
        state.subbanks = if subbanks.is_empty() || subbanks.len() == 1 && subbanks[0].color.is_empty() {
            vec![Arc::new(USubbank::new("", "", "", &["C1-B7".to_string()]))]
        } else {
            subbanks.iter().map(|s| Arc::new(USubbank::new(&s.color, &s.prefix, &s.suffix, s.tone_ranges.as_deref().unwrap_or(&[])))).collect()
        };
    }

    fn load_phonemes(&self, state: &mut LoadedState, base_path: Result<PathBuf, String>) {
        let base_path = match base_path {
            Ok(path) => path,
            Err(error) => {
                log::error!("{error} for {}", self.name());
                state.errors.push(error);
                return;
            }
        };
        let table_path = utils::dic_path(&base_path, TABLE_FILE);
        match read_text(&table_path, encoding_rs::UTF_8) {
            Ok(text) => load_table(&text, &mut state.table, &mut state.phonemes),
            Err(e) => {
                state.errors.push(format!("Failed to load {TABLE_FILE}: {e}"));
                log::error!("Failed to load {} for {}: {e:#}", table_path.display(), self.name());
            }
        }
        let conf_path = utils::dic_path(&base_path, CONF_FILE);
        match read_text(&conf_path, encoding_rs::UTF_8) {
            Ok(text) => load_conf(&text, &mut state.phonemes),
            Err(e) => {
                state.errors.push(format!("Failed to load {CONF_FILE}: {e}"));
                log::error!("Failed to load {} for {}: {e:#}", conf_path.display(), self.name());
            }
        }
        state.phonemes.insert("pau".into());
        state.phonemes.insert("br".into());
    }

    fn load_avatar(&self, state: &mut LoadedState) {
        state.avatar_data = match self.avatar_path().filter(|p| p.is_file()) {
            None => {
                log::error!("Avatar can't be found");
                None
            }
            Some(path) => match std::fs::read(&path) {
                Ok(bytes) => Some(Arc::new(bytes)),
                Err(e) => {
                    log::error!("Failed to load avatar data. {e}");
                    None
                }
            },
        };
    }

    fn load_with(&self, state: &mut LoadedState, resolve: impl FnOnce(&str) -> Result<PathBuf, String>) {
        let mut hash = HashWriter::default();
        hash.string(&self.name());
        state.voicebank_name_hash = hash.digest();
        state.phonemes.clear();
        state.table.clear();
        state.otos.clear();
        state.subbanks.clear();

        self.load_info(state);
        self.load_subbanks(state);
        let base_path = resolve(&state.singer_version);
        self.load_phonemes(state, base_path);
        state.otos = state.phonemes.iter().map(|p| Arc::new(UOto::dummy(p))).collect();
        self.load_avatar(state);
    }
}

impl Singer for NeutrinoSinger {
    fn id(&self) -> String {
        self.voicebank.read().id.clone()
    }
    fn name(&self) -> String {
        self.voicebank.read().name.clone()
    }
    fn localized_names(&self) -> Option<HashMap<String, String>> {
        let voicebank = self.voicebank.read();
        (!voicebank.localized_names.is_empty()).then(|| voicebank.localized_names.clone())
    }
    fn search_terms(&self) -> Vec<String> {
        self.voicebank.read().search_terms.clone()
    }
    fn singer_type(&self) -> USingerType {
        self.voicebank.read().singer_type
    }
    fn base_path(&self) -> String {
        self.voicebank.read().base_path.to_string_lossy().into_owned()
    }
    fn author(&self) -> String {
        self.voicebank.read().author.clone()
    }
    fn voice(&self) -> String {
        self.voicebank.read().voice.clone()
    }
    fn location(&self) -> String {
        self.location_path().to_string_lossy().into_owned()
    }
    fn web(&self) -> String {
        self.voicebank.read().web.clone()
    }
    fn version(&self) -> String {
        self.singer_version()
    }
    fn other_info(&self) -> String {
        self.voicebank.read().other_info.clone()
    }
    fn errors(&self) -> Vec<String> {
        self.state.read().errors.clone()
    }
    fn avatar(&self) -> String {
        self.avatar_path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }
    fn avatar_data(&self) -> Option<Arc<Vec<u8>>> {
        self.state.read().avatar_data.clone()
    }
    fn portrait(&self) -> String {
        self.portrait_path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }
    fn portrait_opacity(&self) -> f32 {
        self.voicebank.read().portrait_opacity
    }
    fn portrait_height(&self) -> i32 {
        self.voicebank.read().portrait_height
    }
    fn sample(&self) -> String {
        let sample = self.voicebank.read().sample.clone();
        self.resolve(&sample).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }
    fn default_phonemizer(&self) -> String {
        self.voicebank.read().default_phonemizer.clone()
    }
    fn text_file_encoding(&self) -> TextEncoding {
        text::to_text_encoding(self.voicebank.read().text_file_encoding)
    }
    fn subbanks(&self) -> Vec<Arc<USubbank>> {
        self.state.read().subbanks.clone()
    }
    fn otos(&self) -> Vec<Arc<UOto>> {
        self.state.read().otos.clone()
    }
    fn found(&self) -> bool {
        true
    }
    fn loaded(&self) -> bool {
        self.loaded.load(Ordering::SeqCst)
    }

    fn ensure_loaded(&self) {
        if !self.loaded() {
            self.reload();
        }
    }

    fn reload(&self) {
        let mut state = self.state.write();
        state.errors.clear();
        let reloaded = self.voicebank.write().reload();
        if let Err(e) = reloaded {
            let file = self.voicebank.read().file.display().to_string();
            state.errors.push(format!("Failed to load {file}: {e}"));
            log::error!("Failed to load {file}: {e:#}");
            return;
        }
        self.load_with(&mut state, utils::resolve_base_path);
        self.loaded.store(true, Ordering::SeqCst);
    }

    fn try_get_oto(&self, phoneme: &str) -> Option<Arc<UOto>> {
        let state = self.state.read();
        split_whitespace_keep_empty(phoneme).iter().all(|p| state.phonemes.contains(*p)).then(|| Arc::new(UOto::dummy(phoneme)))
    }

    fn get_suggestions(&self, text: &str, _is_alias: bool) -> Vec<(String, Arc<UOto>)> {
        let text = text.to_lowercase().replace(' ', "");
        self.state.read().table.keys().filter(|key| text.is_empty() || key.contains(&text)).map(|key| (key.clone(), Arc::new(UOto::dummy(key)))).collect()
    }

    fn load_portrait(&self) -> Option<Vec<u8>> {
        self.portrait_path().and_then(|p| std::fs::read(p).ok())
    }

    fn load_sample(&self) -> Option<Vec<u8>> {
        let sample = self.sample();
        if sample.is_empty() {
            return None;
        }
        std::fs::read(Path::new(&sample)).ok()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installation(dir: &Path) -> PathBuf {
        let base = dir.join("NEUTRINO");
        let dic = base.join("settings").join("dic");
        std::fs::create_dir_all(&dic).unwrap();
        std::fs::write(dic.join(TABLE_FILE), "か k a\n# comment\nきゃ ky a\r\nん N\n").unwrap();
        std::fs::write(dic.join(CONF_FILE), "VOWELS=\"a,i,u,e,o,N\"\nPHONEME_CL=\"cl\"\n").unwrap();
        base
    }

    fn singer(dir: &Path, info: &str) -> Arc<NeutrinoSinger> {
        let model = dir.join("model");
        std::fs::create_dir_all(&model).unwrap();
        std::fs::write(model.join("info.toml"), info).unwrap();
        NeutrinoSinger::new(Voicebank { file: model.join("character.txt"), name: "ネウトリノ".into(), ..Default::default() })
    }

    #[test]
    fn phonemes_come_from_the_installation_dictionary() {
        let dir = tempfile::tempdir().unwrap();
        let base = installation(dir.path());
        let singer = singer(dir.path(), "[acoustic]\nversion = \"2.7.0\"\nversion_x = 1\n");

        singer.load_with(&mut singer.state.write(), |version| {
            assert_eq!(version, "2.7.0");
            Ok(base.clone())
        });

        assert!(singer.errors().is_empty(), "{:?}", singer.errors());
        assert_eq!(singer.version(), "2.7.0");
        let aliases: Vec<String> = singer.otos().iter().map(|o| o.alias.clone()).collect();
        assert_eq!(aliases, vec!["k", "a", "ky", "N", "i", "u", "e", "o", "cl", "pau", "br"]);
        assert!(singer.try_get_oto("ky a").is_some());
        assert!(singer.try_get_oto("ky x").is_none());
        let keys: Vec<String> = singer.get_suggestions("キ ャ", false).into_iter().map(|(k, _)| k).collect();
        assert!(keys.is_empty());
        let keys: Vec<String> = singer.get_suggestions("", false).into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, vec!["か", "きゃ", "ん"]);
        assert_eq!(singer.subbanks().len(), 1);
    }

    #[test]
    fn root_version_wins_and_missing_installations_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let singer = singer(dir.path(), "version = 'v3.2.2'\n[Acoustic]\nversion = '2.7.0'\n");

        singer.load_with(&mut singer.state.write(), |version| Err(format!("Unsupported NEUTRINO version: {version}")));

        assert_eq!(singer.version(), "v3.2.2");
        assert_eq!(singer.errors(), vec!["Unsupported NEUTRINO version: v3.2.2".to_string()]);
        assert!(singer.otos().is_empty());
    }
}
