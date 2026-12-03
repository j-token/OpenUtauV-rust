//! `NotesCanvas`'s playback note effects: the note under the play position fades towards the
//! selected note colour and hops once when it starts, and all notes orbit while playing.

use gpui::Rgba;
use openutau_core::ustx::{NoteId, PartId, UProject, UVoicePart};
use openutau_core::util::preferences::SerializablePreferences;

/// `highlightTimer`: 30 frames a second.
pub const FRAME_MS: u64 = 1000 / 30;

/// A note in the open part or in another part on its track.
pub type NoteRef = (PartId, NoteId);

/// The playback effect preferences, all off in low performance mode, with the clamps the
/// canvas applies.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    pub highlight: bool,
    pub bounce: bool,
    pub orbit: bool,
    pub fade_in_per_second: f32,
    pub fade_out_per_second: f32,
    pub bounce_seconds: f32,
    pub bounce_height: f64,
}

impl Settings {
    pub fn from_prefs(prefs: &SerializablePreferences) -> Self {
        let on = !prefs.low_performance_mode;
        Settings {
            highlight: prefs.show_playback_note_highlight && on,
            bounce: prefs.show_playback_note_bounce && on,
            orbit: prefs.show_playback_note_orbit && on,
            fade_in_per_second: prefs.playback_highlight_fade_in_per_second.clamp(0.1, 30.0) as f32,
            fade_out_per_second: prefs.playback_highlight_fade_out_per_second.clamp(0.1, 30.0) as f32,
            bounce_seconds: prefs.playback_note_bounce_duration.clamp(0.05, 2.0) as f32,
            bounce_height: prefs.playback_note_bounce_height.clamp(1.0, 40.0),
        }
    }

    pub fn any(&self) -> bool {
        self.highlight || self.bounce || self.orbit
    }
}

#[derive(Default)]
pub struct PlaybackHighlight {
    active: Option<NoteRef>,
    fading: Option<NoteRef>,
    active_highlight: f32,
    fading_highlight: f32,
    bounce_elapsed: f32,
    orbit_elapsed: f32,
}

/// Where a note is drawn on playback: moved by `offset` and turned by `angle` radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub offset: (f64, f64),
    pub angle: Option<f64>,
}

impl PlaybackHighlight {
    pub fn active(&self) -> Option<NoteRef> {
        self.active
    }

    /// `UpdatePlaybackHighlight` after `dt` seconds, towards `target`. `tempo_scale` speeds the
    /// orbit up with the tempo. Returns whether the drawing changed and whether the timer runs.
    pub fn step(&mut self, target: Option<NoteRef>, dt: f32, settings: &Settings, playing: bool, tempo_scale: f32) -> (bool, bool) {
        let dt = dt.clamp(0.0, 0.1);
        let mut changed = false;
        if target != self.active {
            if self.active.is_some() && self.active_highlight > 0.001 {
                self.fading = self.active;
                self.fading_highlight = self.active_highlight;
            }
            self.active = target;
            self.active_highlight = 0.0;
            self.bounce_elapsed = 0.0;
            changed = true;
        }
        let active_target = if settings.highlight && self.active.is_some() { 1.0 } else { 0.0 };
        let active = move_towards(self.active_highlight, active_target, settings.fade_in_per_second * dt);
        changed |= active != self.active_highlight;
        self.active_highlight = active;
        let fading = move_towards(self.fading_highlight, 0.0, settings.fade_out_per_second * dt);
        changed |= fading != self.fading_highlight;
        self.fading_highlight = fading;
        if self.fading_highlight <= 0.001 {
            self.fading = None;
            self.fading_highlight = 0.0;
        }
        let bouncing = settings.bounce && self.active.is_some() && self.bounce_elapsed < settings.bounce_seconds;
        if bouncing {
            self.bounce_elapsed += dt;
            changed = true;
        }
        let orbiting = settings.orbit && playing;
        if orbiting {
            self.orbit_elapsed += dt * tempo_scale;
            changed = true;
        }
        let needed = self.active_highlight > 0.001 || self.fading_highlight > 0.001 || bouncing || orbiting;
        (changed, needed || (settings.any() && playing))
    }

    /// How far a note is blended towards the highlight colour.
    pub fn highlight(&self, note: NoteRef, show_highlight: bool) -> f32 {
        if !show_highlight {
            0.0
        } else if Some(note) == self.active {
            self.active_highlight
        } else if Some(note) == self.fading {
            self.fading_highlight
        } else {
            0.0
        }
    }

    /// `GetPlaybackAnimationOffset` and `GetPlaybackRotation`: the bounce lifts the active note
    /// and the orbit circles and turns every note, seeded by its position.
    pub fn motion(&self, note: NoteRef, note_position: i32, settings: &Settings, playing: bool, track_height: f64) -> Motion {
        if !playing {
            return Motion::default();
        }
        let mut motion = Motion::default();
        if settings.bounce && Some(note) == self.active {
            let progress = (self.bounce_elapsed / settings.bounce_seconds).clamp(0.0, 1.0) as f64;
            motion.offset.1 -= (progress * std::f64::consts::PI).sin() * settings.bounce_height.min(track_height * 0.4);
        }
        if settings.orbit {
            let elapsed = self.orbit_elapsed as f64;
            let (x, y) = super::rainbow::orbit_offset(note_position as f64, elapsed, track_height);
            motion.offset.0 += x;
            motion.offset.1 += y;
            motion.angle = Some(super::rainbow::orbit_angle(note_position as f64, elapsed));
        }
        motion
    }
}

/// `GetPlaybackOrbitTempoScale`: gentle, and capped so fast sections stay readable.
pub fn orbit_tempo_scale(bpm: f64) -> f32 {
    let bpm = if bpm.is_finite() && bpm > 0.0 { bpm } else { 120.0 };
    (bpm / 120.0).sqrt().clamp(0.75, 1.5) as f32
}

fn move_towards(value: f32, target: f32, delta: f32) -> f32 {
    if (target - value).abs() <= delta {
        target
    } else {
        value + (target - value).signum() * delta
    }
}

/// `BlendBrush`, with the amount in 255 steps.
pub fn blend(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    if amount <= 0.001 {
        return from;
    }
    let t = (amount * 255.0).round().clamp(0.0, 255.0) / 255.0;
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Rgba { r: lerp(from.r, to.r), g: lerp(from.g, to.g), b: lerp(from.b, to.b), a: lerp(from.a, to.a) }
}

/// `FindVoiceNoteAtTick`: the note covering a tick of the open part, in it or in another part on
/// its track, preferring the open part's and then the one starting last.
pub fn find_note_at_tick(project: &UProject, part: &UVoicePart, tick: i32) -> Option<NoteRef> {
    let others = project.parts.iter().filter_map(|p| p.as_voice()).filter(|p| p.track_no == part.track_no && p.id != part.id);
    let candidates = |p: &UVoicePart| {
        let offset = p.position - part.position;
        p.notes
            .iter()
            .filter(move |note| note.left_bound() + offset <= tick && tick < note.right_bound() + offset)
            .map(move |note| (note.left_bound() + offset, (p.id, note.id)))
            .collect::<Vec<_>>()
    };
    let latest = |notes: Vec<(i32, NoteRef)>| notes.into_iter().max_by_key(|(left, _)| *left).map(|(_, note)| note);
    latest(candidates(part)).or_else(|| latest(others.flat_map(candidates).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openutau_core::ustx::UPart;

    #[test]
    fn the_note_at_the_play_position_is_looked_up_in_the_open_part_then_the_others_on_its_track() {
        let mut project = UProject::default();
        let mut open = UVoicePart { id: 1, duration: 1920, ..Default::default() };
        let first = project.create_note_at(60, 0, 480);
        let second = project.create_note_at(62, 480, 480);
        let (first_id, second_id) = (first.id, second.id);
        open.insert_note(first);
        open.insert_note(second);
        let mut other = UVoicePart { id: 2, position: 1920, duration: 1920, ..Default::default() };
        let later = project.create_note_at(64, 0, 480);
        let later_id = later.id;
        other.insert_note(later);
        project.parts.push(UPart::Voice(other));

        assert_eq!(find_note_at_tick(&project, &open, 100), Some((1, first_id)));
        assert_eq!(find_note_at_tick(&project, &open, 500), Some((1, second_id)));
        assert_eq!(find_note_at_tick(&project, &open, 2000), Some((2, later_id)));
        assert_eq!(find_note_at_tick(&project, &open, 1000), None);
    }

    fn defaults() -> Settings {
        Settings::from_prefs(&SerializablePreferences::default())
    }

    #[test]
    fn a_new_note_fades_in_while_the_previous_one_fades_out() {
        let settings = Settings { highlight: true, bounce: false, ..defaults() };
        let mut highlight = PlaybackHighlight::default();
        highlight.step(Some((1, 10)), 0.1, &settings, false, 1.0);

        let (changed, running) = highlight.step(Some((1, 11)), 0.05, &settings, false, 1.0);

        assert!(changed && running);
        assert!((highlight.highlight((1, 11), true) - 0.4).abs() < 1e-6);
        assert!((highlight.highlight((1, 10), true) - 0.49).abs() < 1e-6);
    }

    #[test]
    fn the_bounce_peaks_halfway_and_stops_after_its_duration() {
        let settings = Settings { highlight: false, bounce: true, ..defaults() };
        let mut highlight = PlaybackHighlight::default();
        highlight.step(Some((1, 10)), 0.0, &settings, false, 1.0);
        highlight.step(Some((1, 10)), 0.1, &settings, false, 1.0);
        highlight.step(Some((1, 10)), 0.025, &settings, false, 1.0);

        let motion = highlight.motion((1, 10), 0, &settings, true, 100.0);
        assert!((motion.offset.1 + 12.0).abs() < 1e-6);
        highlight.step(Some((1, 10)), 0.1, &settings, false, 1.0);
        highlight.step(Some((1, 10)), 0.1, &settings, false, 1.0);
        assert_eq!(highlight.step(Some((1, 10)), 0.1, &settings, false, 1.0), (false, false));
    }

    #[test]
    fn the_orbit_keeps_the_timer_running_while_playing_and_turns_the_notes() {
        let settings = Settings { highlight: false, orbit: true, ..defaults() };
        let mut highlight = PlaybackHighlight::default();

        assert_eq!(highlight.step(None, 0.05, &settings, true, 1.0), (true, true));
        assert!(highlight.motion((1, 10), 480, &settings, true, 20.0).angle.is_some());
        assert_eq!(highlight.motion((1, 10), 480, &settings, false, 20.0), Motion::default());
        assert_eq!(highlight.step(None, 0.05, &settings, false, 1.0), (false, false));
    }

    #[test]
    fn low_performance_mode_turns_every_effect_off() {
        let prefs = SerializablePreferences {
            low_performance_mode: true,
            show_playback_note_orbit: true,
            show_playback_note_bounce: true,
            ..Default::default()
        };
        assert!(!Settings::from_prefs(&prefs).any());
    }

    #[test]
    fn the_orbit_tempo_scale_is_gentle_and_capped() {
        assert_eq!(orbit_tempo_scale(120.0), 1.0);
        assert_eq!(orbit_tempo_scale(480.0), 1.5);
        assert_eq!(orbit_tempo_scale(30.0), 0.75);
        assert_eq!(orbit_tempo_scale(f64::NAN), 1.0);
    }
}
