//! The singer's portrait behind the notes and the avatar at the piano roll's top left
//! (`NotesViewModel.LoadPortrait`).

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use gpui::RenderImage;
use image::imageops::FilterType;
use openutau_core::lip_sync;
use openutau_core::ustx::{SingerRef, UVoicePart};
use openutau_core::util::time_axis::TimeAxis;

pub struct Portrait {
    /// Already scaled to `width` x `height`, as `ResizePortrait` keeps only the scaled bitmap:
    /// a voicebank portrait can be thousands of pixels tall.
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
    pub opacity: f32,
}

/// An image of a lip sync set: the singer's own (`None`) or the one of a viseme.
pub type LipSyncKey = Option<&'static str>;

type LoadedPortraits = (Option<Portrait>, HashMap<&'static str, Portrait>);

/// The images of the open part's singer, loaded again only when its files change.
#[derive(Default)]
pub struct SingerImages {
    portrait_source: Option<String>,
    pub portrait: Option<Portrait>,
    lip_sync_portraits: HashMap<&'static str, Portrait>,
    portrait_loading: Option<Receiver<LoadedPortraits>>,
    avatar_source: Option<String>,
    pub avatar: Option<Arc<gpui::Image>>,
    lip_sync_avatars: HashMap<&'static str, Arc<gpui::Image>>,
    /// `currentVowel`.
    current_viseme: Option<&'static str>,
    portrait_blender: LipSyncBlender,
    avatar_blender: LipSyncBlender,
}

impl SingerImages {
    pub fn update(&mut self, singer: Option<&SingerRef>, show_portrait: bool, show_icon: bool) {
        let avatar_source = singer.filter(|_| show_icon).map(|singer| singer.avatar()).filter(|path| !path.is_empty());
        if avatar_source != self.avatar_source {
            self.avatar_blender.reset();
            self.lip_sync_avatars.clear();
            self.avatar = singer.zip(avatar_source.as_ref()).and_then(|(singer, _)| singer.avatar_data()).and_then(|bytes| image(&bytes));
            if let (Some(singer), Some(_)) = (singer, &self.avatar) {
                self.lip_sync_avatars = load_lip_sync_avatars(singer);
            }
            self.current_viseme = None;
            self.avatar_source = avatar_source;
        }

        let portrait_source = singer.filter(|_| show_portrait).map(|singer| singer.portrait()).filter(|path| !path.is_empty());
        if portrait_source != self.portrait_source {
            self.portrait = None;
            self.portrait_blender.reset();
            self.lip_sync_portraits.clear();
            self.portrait_loading = singer.zip(portrait_source.as_ref()).map(|(singer, _)| start_loading_portrait(singer.clone()));
            self.portrait_source = portrait_source;
        }
        self.take_loaded_portrait();
    }

    /// Whether a portrait is still decoding; the view draws again until it is not.
    pub fn is_loading(&self) -> bool {
        self.portrait_loading.is_some()
    }

    fn take_loaded_portrait(&mut self) {
        let Some(loading) = &self.portrait_loading else {
            return;
        };
        match loading.try_recv() {
            Ok((portrait, lip_sync)) => {
                self.portrait = portrait;
                self.lip_sync_portraits = lip_sync;
                self.current_viseme = None;
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {}
        }
        self.portrait_loading = None;
    }

    /// `UpdateLipSync`: shows the images of `viseme`, or the singer's own ones for `None` or a
    /// viseme the set lacks.
    pub fn update_lip_sync(&mut self, viseme: Option<&'static str>, smooth: bool, now: Instant) {
        if self.lip_sync_portraits.is_empty() && self.lip_sync_avatars.is_empty() {
            return;
        }
        if viseme == self.current_viseme {
            return;
        }
        self.current_viseme = viseme;
        if self.portrait.is_some() && !self.lip_sync_portraits.is_empty() {
            let key = viseme.filter(|v| self.lip_sync_portraits.contains_key(v));
            self.portrait_blender.show(key, smooth, now);
        }
        if self.avatar.is_some() && !self.lip_sync_avatars.is_empty() {
            let key = viseme.filter(|v| self.lip_sync_avatars.contains_key(v));
            self.avatar_blender.show(key, smooth, now);
        }
    }

    /// Whether a blend is under way; the view draws again until it ends.
    pub fn is_blending(&self) -> bool {
        self.portrait_blender.is_blending() || self.avatar_blender.is_blending()
    }

    /// The portrait images to draw, bottom first, with the opacity each is drawn at.
    pub fn portrait_layers(&mut self, now: Instant) -> Vec<(&Portrait, f32)> {
        let Some(base) = &self.portrait else {
            return Vec::new();
        };
        let layers = self.portrait_blender.layers(now);
        if layers.is_empty() {
            return vec![(base, 1.0)];
        }
        layers.into_iter().map(|(key, alpha)| (key.and_then(|k| self.lip_sync_portraits.get(k)).unwrap_or(base), alpha)).collect()
    }

    /// The avatar images to draw, bottom first, with the opacity each is drawn at.
    pub fn avatar_layers(&mut self, now: Instant) -> Vec<(Arc<gpui::Image>, f32)> {
        let Some(base) = &self.avatar else {
            return Vec::new();
        };
        let layers = self.avatar_blender.layers(now);
        if layers.is_empty() {
            return vec![(base.clone(), 1.0)];
        }
        layers.into_iter().map(|(key, alpha)| (key.and_then(|k| self.lip_sync_avatars.get(k)).unwrap_or(base).clone(), alpha)).collect()
    }
}

/// `LipSyncBlender`: a change of image fades the new one in over [`lip_sync::BLEND_MS`] on top
/// of what showed, including a fade still under way.
#[derive(Default)]
pub struct LipSyncBlender {
    shown: Option<LipSyncKey>,
    /// The frame the target fades in over, bottom first.
    from: Vec<(LipSyncKey, f32)>,
    target: Option<LipSyncKey>,
    started: Option<Instant>,
}

impl LipSyncBlender {
    pub fn show(&mut self, next: LipSyncKey, smooth: bool, now: Instant) {
        if Some(next) == self.target.or(self.shown) {
            return;
        }
        if !smooth || (self.shown.is_none() && self.target.is_none()) {
            self.reset();
            self.shown = Some(next);
            return;
        }
        if self.target.is_some() {
            self.from = self.layers(now);
        } else {
            self.from = self.shown.map(|key| vec![(key, 1.0)]).unwrap_or_default();
        }
        self.target = Some(next);
        self.started = Some(now);
    }

    pub fn reset(&mut self) {
        *self = LipSyncBlender::default();
    }

    pub fn is_blending(&self) -> bool {
        self.target.is_some()
    }

    /// `Tick`: the frame at `now`; empty while nothing went through the blender.
    pub fn layers(&mut self, now: Instant) -> Vec<(LipSyncKey, f32)> {
        let Some(target) = self.target else {
            return self.shown.map(|key| vec![(key, 1.0)]).unwrap_or_default();
        };
        let elapsed = self.started.map_or(0.0, |started| now.saturating_duration_since(started).as_nanos() as f64 / 1e6);
        let t = (elapsed / lip_sync::BLEND_MS as f64).min(1.0);
        if t >= 1.0 {
            self.shown = Some(target);
            self.target = None;
            self.from.clear();
            return vec![(target, 1.0)];
        }
        let mut layers = self.from.clone();
        layers.push((target, t as f32));
        layers
    }
}

/// `LoadPortrait` decodes on a worker (`Task.Run`), so a large portrait does not hold up the view.
fn start_loading_portrait(singer: SingerRef) -> Receiver<LoadedPortraits> {
    let (sender, receiver) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("portrait-load".into()).spawn(move || {
        let portrait = load_portrait(&singer);
        let lip_sync = if portrait.is_some() { load_lip_sync_portraits(&singer) } else { HashMap::new() };
        let _ = sender.send((portrait, lip_sync));
    });
    if let Err(e) = spawned {
        log::error!("Failed to start loading the portrait: {e}");
    }
    receiver
}

/// `LoadLipSyncPortraits`.
fn load_lip_sync_portraits(singer: &SingerRef) -> HashMap<&'static str, Portrait> {
    if singer.lip_sync_portraits().is_empty() {
        return HashMap::new();
    }
    let mut portraits = HashMap::new();
    for key in lip_sync::VISEMES {
        if let Some(bytes) = singer.load_lip_sync_portrait(key) {
            match decode_portrait(&bytes, singer) {
                Ok(portrait) => {
                    portraits.insert(key, portrait);
                }
                Err(e) => log::error!("Failed to load lipsync portrait '{key}' for {}: {e}", singer.name()),
            }
        }
    }
    portraits
}

/// `LoadLipSyncAvatars`.
fn load_lip_sync_avatars(singer: &SingerRef) -> HashMap<&'static str, Arc<gpui::Image>> {
    if singer.lip_sync_avatars().is_empty() {
        return HashMap::new();
    }
    let mut avatars = HashMap::new();
    for key in lip_sync::VISEMES {
        if let Some(bytes) = singer.load_lip_sync_avatar(key) {
            match image(&bytes) {
                Some(avatar) => {
                    avatars.insert(key, avatar);
                }
                None => log::error!("Failed to load lipsync avatar '{key}' for {}", singer.name()),
            }
        }
    }
    avatars
}

fn load_portrait(singer: &SingerRef) -> Option<Portrait> {
    let bytes = singer.load_portrait()?;
    match decode_portrait(&bytes, singer) {
        Ok(portrait) => Some(portrait),
        Err(e) => {
            log::error!("Failed to load Portrait {}: {e}", singer.portrait());
            None
        }
    }
}

/// `ResizePortrait` of the decoded image, in the BGRA order `RenderImage` takes.
fn decode_portrait(bytes: &[u8], singer: &SingerRef) -> Result<Portrait, image::ImageError> {
    let decoded = image::load_from_memory(bytes)?.into_rgba8();
    let (width, height) = portrait_size(decoded.width(), decoded.height(), singer.portrait_height());
    let mut scaled = if (width, height) == decoded.dimensions() {
        decoded
    } else {
        image::imageops::resize(&decoded, width, height, FilterType::CatmullRom)
    };
    for pixel in scaled.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(scaled)]));
    Ok(Portrait { image, width: width as f32, height: height as f32, opacity: singer.portrait_opacity() })
}

/// `ComputeViseme`: none while playback is stopped, else the shape [`lip_sync::BLEND_MS`]
/// ahead of the play position, closed where nothing is sung.
pub fn compute_viseme(time_axis: &TimeAxis, part: Option<&UVoicePart>, rel_tick: i32, playing: bool) -> Option<&'static str> {
    if !playing {
        return None;
    }
    let Some(part) = part else {
        return Some("n");
    };
    let lead = lip_sync::lead_tick(time_axis, part.position + rel_tick) - part.position;
    lip_sync::viseme_at(&part.phonemes, lead).or(Some("n"))
}

/// `ResizePortrait`: to `portrait_height` when it is set, else down to 800 px when taller.
fn portrait_size(width: u32, height: u32, portrait_height: i32) -> (u32, u32) {
    let target_height = match portrait_height {
        0 if height > 800 => 800,
        0 => return (width, height),
        h => h.max(0) as u32,
    };
    let target_width = (target_height as f64 * width as f64 / height as f64).round() as u32;
    (target_width.max(1), target_height)
}

fn image(bytes: &[u8]) -> Option<Arc<gpui::Image>> {
    let format = match bytes {
        [0x89, b'P', b'N', b'G', ..] => gpui::ImageFormat::Png,
        [0xFF, 0xD8, ..] => gpui::ImageFormat::Jpeg,
        [b'G', b'I', b'F', ..] => gpui::ImageFormat::Gif,
        [b'B', b'M', ..] => gpui::ImageFormat::Bmp,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => gpui::ImageFormat::Webp,
        _ => return None,
    };
    Some(Arc::new(gpui::Image::from_bytes(format, bytes.to_vec())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tall_portrait_without_a_height_shrinks_to_800() {
        assert_eq!(portrait_size(1000, 1600, 0), (500, 800));
        assert_eq!(portrait_size(300, 600, 0), (300, 600));
        assert_eq!(portrait_size(300, 600, 300), (150, 300));
    }

    #[test]
    fn the_blender_fades_in_over_80_ms_from_the_frame_it_shows() {
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let mut blender = LipSyncBlender::default();
        assert!(blender.layers(start).is_empty());
        // Nothing went through it yet, so the first change does not fade.
        blender.show(Some("a"), true, start);
        assert_eq!(blender.layers(start), vec![(Some("a"), 1.0)]);
        blender.show(Some("a"), true, at(10));
        assert!(!blender.is_blending());
        blender.show(Some("o"), true, at(0));
        assert_eq!(blender.layers(at(40)), vec![(Some("a"), 1.0), (Some("o"), 0.5)]);
        blender.show(None, true, at(40));
        assert_eq!(blender.layers(at(60)), vec![(Some("a"), 1.0), (Some("o"), 0.5), (None, 0.25)]);
        assert_eq!(blender.layers(at(120)), vec![(None, 1.0)]);
        assert!(!blender.is_blending());
        blender.show(Some("i"), false, at(130));
        assert_eq!(blender.layers(at(130)), vec![(Some("i"), 1.0)]);
    }

    #[test]
    fn compute_viseme_is_closed_off_the_phonemes_and_none_when_stopped() {
        use openutau_core::ustx::UPhoneme;
        let axis = TimeAxis::default();
        let mut part = UVoicePart::default();
        part.position = 480;
        let mut phoneme = UPhoneme::default();
        phoneme.phoneme = "o".into();
        phoneme.duration = 480;
        phoneme.parent = Some(0);
        part.phonemes = vec![phoneme];
        assert_eq!(compute_viseme(&axis, Some(&part), 0, false), None);
        assert_eq!(compute_viseme(&axis, None, 0, true), Some("n"));
        // 80 ms ahead at 120 BPM is 77 ticks: the "o" ends at 480, so 403 is its last tick.
        assert_eq!(compute_viseme(&axis, Some(&part), 402, true), Some("o"));
        assert_eq!(compute_viseme(&axis, Some(&part), 403, true), Some("n"));
    }
}
