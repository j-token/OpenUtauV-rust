//! `CoeiroinkSinger`: a COEIROINK speaker folder whose styles are ONNX models exported next to it.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use openutau_classic::{text, Voicebank};
use openutau_core::ustx::{Singer, SingerRef, TextEncoding, UOto, USingerType, USubbank};
use parking_lot::RwLock;

use crate::config::{CoeiroinkConfig, CoeiroinkStyle, EXPORTER_URL};
use crate::kana;

#[derive(Default)]
struct LoadedState {
    config: Option<CoeiroinkConfig>,
    errors: Vec<String>,
    subbanks: Vec<Arc<USubbank>>,
    otos: Vec<Arc<UOto>>,
    avatar_data: Option<Arc<Vec<u8>>>,
}

pub struct CoeiroinkSinger {
    voicebank: RwLock<Voicebank>,
    state: RwLock<LoadedState>,
    loaded: AtomicBool,
}

impl CoeiroinkSinger {
    pub fn new(voicebank: Voicebank) -> Arc<Self> {
        Arc::new(Self { voicebank: RwLock::new(voicebank), state: RwLock::default(), loaded: AtomicBool::new(false) })
    }

    pub fn create(voicebank: Voicebank) -> SingerRef {
        Self::new(voicebank)
    }

    pub fn location_path(&self) -> PathBuf {
        self.voicebank.read().dir()
    }

    pub fn config(&self) -> Option<CoeiroinkConfig> {
        self.state.read().config.clone()
    }

    /// `GetStyle`: the style named by the suffix, else the first.
    pub fn get_style(&self, suffix: Option<&str>) -> Option<CoeiroinkStyle> {
        let state = self.state.read();
        let styles = &state.config.as_ref()?.styles;
        let named = suffix.filter(|s| !s.is_empty()).and_then(|suffix| styles.iter().find(|s| s.name == suffix));
        named.or_else(|| styles.first()).cloned()
    }

    fn avatar_path(&self) -> Option<PathBuf> {
        if let Some(image) = self.voicebank.read().image.clone() {
            return Some(self.location_path().join(image));
        }
        self.state.read().config.as_ref()?.styles.iter().find(|s| s.icon.is_file()).map(|s| s.icon.clone())
    }

    fn portrait_path(&self) -> Option<PathBuf> {
        if let Some(portrait) = self.voicebank.read().portrait.clone() {
            return Some(self.location_path().join(portrait));
        }
        Some(self.location_path().join("portrait.png")).filter(|p| p.is_file())
    }

    /// The first wav of voice_samples, by name ignoring case.
    fn sample_from_folder(&self) -> Option<PathBuf> {
        let dir = self.location_path().join("voice_samples");
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
            .collect();
        files.sort_by_key(|p| p.to_string_lossy().to_uppercase());
        files.into_iter().next()
    }

    fn sample_path(&self) -> Option<PathBuf> {
        match self.voicebank.read().sample.clone() {
            Some(sample) => Some(self.location_path().join(sample)),
            None => self.sample_from_folder(),
        }
    }

    fn load(&self, state: &mut LoadedState) -> anyhow::Result<()> {
        let config = CoeiroinkConfig::load(&self.location_path())?;
        let all_tones = ["C1-B7".to_string()];
        state.subbanks = vec![Arc::new(USubbank::new("", "", "", &all_tones))];
        for style in &config.styles {
            state.subbanks.push(Arc::new(USubbank::new(&style.name, "", &style.name, &all_tones)));
            if !style.is_exported() {
                state.errors.push(format!("ONNX models of the style \"{}\" are missing. Export them with {EXPORTER_URL}", style.name));
            }
        }
        if config.styles.is_empty() {
            state.errors.push("metas.json has no styles.".into());
        }
        let mut seen = HashSet::new();
        state.otos = kana::all_kana().filter(|k| seen.insert(*k)).map(|k| Arc::new(UOto::dummy(k))).collect();
        state.config = Some(config);
        Ok(())
    }

    fn load_avatar(&self) {
        let data = self.avatar_path().filter(|p| p.is_file()).and_then(|path| match std::fs::read(&path) {
            Ok(bytes) => Some(Arc::new(bytes)),
            Err(e) => {
                log::error!("Failed to load avatar data. {e}");
                None
            }
        });
        self.state.write().avatar_data = data;
    }
}

impl Singer for CoeiroinkSinger {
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
        let version = self.voicebank.read().version.clone();
        if version.is_empty() {
            return self.state.read().config.as_ref().map(|c| c.version.clone()).unwrap_or_default();
        }
        version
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
        self.sample_path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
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
        self.state.write().errors.clear();
        let reloaded = self.voicebank.write().reload();
        let loaded = reloaded.and_then(|_| self.load(&mut self.state.write()));
        match loaded {
            Ok(()) => {
                self.load_avatar();
                self.loaded.store(true, Ordering::SeqCst);
            }
            Err(e) => {
                let file = self.voicebank.read().file.display().to_string();
                self.state.write().errors.push(format!("Failed to load {file}: {e}"));
                log::error!("Failed to load {file}: {e:#}");
            }
        }
    }

    fn try_get_oto(&self, phoneme: &str) -> Option<Arc<UOto>> {
        let known = kana::try_parse(phoneme).is_some() || kana::is_consonant_token(phoneme) || kana::is_rest(phoneme);
        known.then(|| Arc::new(UOto::dummy(phoneme)))
    }

    fn get_suggestions(&self, text: &str, _is_alias: bool) -> Vec<(String, Arc<UOto>)> {
        self.state.read().otos.iter().filter(|o| text.is_empty() || o.alias.contains(text)).map(|o| (o.alias.clone(), o.clone())).collect()
    }

    fn load_portrait(&self) -> Option<Vec<u8>> {
        self.portrait_path().filter(|p| p.is_file()).and_then(|p| std::fs::read(p).ok())
    }

    fn load_sample(&self) -> Option<Vec<u8>> {
        self.sample_path().filter(|p| p.is_file()).and_then(|p| std::fs::read(Path::new(&p)).ok())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speaker(dir: &Path) -> Arc<CoeiroinkSinger> {
        std::fs::write(
            dir.join("metas.json"),
            r#"{"speakerName":"S","version":"2.0","styles":[{"styleName":"のーまる","styleId":0},{"styleName":"ささやき","styleId":1}]}"#,
        )
        .unwrap();
        let model = dir.join("model").join("1");
        std::fs::create_dir_all(&model).unwrap();
        std::fs::write(model.join("duration.onnx"), b"").unwrap();
        std::fs::write(model.join("synth.onnx"), b"").unwrap();
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        std::fs::write(dir.join("icons").join("1.png"), b"png").unwrap();
        std::fs::create_dir_all(dir.join("voice_samples")).unwrap();
        std::fs::write(dir.join("voice_samples").join("b.WAV"), b"").unwrap();
        std::fs::write(dir.join("voice_samples").join("a.wav"), b"").unwrap();
        CoeiroinkSinger::new(Voicebank { file: dir.join("character.txt"), ..Default::default() })
    }

    #[test]
    fn styles_become_subbanks_and_missing_models_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let singer = speaker(dir.path());

        singer.load(&mut singer.state.write()).unwrap();
        singer.load_avatar();

        let suffixes: Vec<String> = singer.subbanks().iter().map(|s| s.suffix.clone()).collect();
        assert_eq!(suffixes, vec!["", "のーまる", "ささやき"]);
        assert_eq!(singer.errors().len(), 1);
        assert!(singer.errors()[0].starts_with("ONNX models of the style \"のーまる\" are missing."));
        assert_eq!(singer.version(), "2.0");
        assert_eq!(singer.get_style(Some("ささやき")).unwrap().id, 1);
        assert_eq!(singer.get_style(Some("other")).unwrap().id, 0);
        assert_eq!(singer.avatar_data().unwrap().as_slice(), b"png");
        assert_eq!(PathBuf::from(singer.sample()), dir.path().join("voice_samples").join("a.wav"));
        assert_eq!(singer.otos()[0].alias, "あ");
        assert!(singer.get_suggestions("きゃ", false).iter().any(|(k, _)| k == "きゃ"));
    }

    #[test]
    fn otos_cover_kana_romaji_consonants_and_rests() {
        let singer = CoeiroinkSinger::new(Voicebank::default());

        assert!(singer.try_get_oto("きゃ").is_some());
        assert!(singer.try_get_oto("k a").is_some());
        assert!(singer.try_get_oto("ts").is_some());
        assert!(singer.try_get_oto("R").is_some());
        assert!(singer.try_get_oto("xyz").is_none());
        assert!(singer.get_style(None).is_none());
    }
}
