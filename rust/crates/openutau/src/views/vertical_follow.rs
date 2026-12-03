//! `NotesViewModel.MaybeAutoScrollVertical`: on playback the piano roll eases up and down to
//! keep the sung note near the middle, ignoring notes far off the melody.

use openutau_core::ustx::UNote;

use super::piano_roll::constants::MAX_TONE;

const OUTLIER_THRESHOLD: i32 = 12;
const MAX_DT: f64 = 0.05;

#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Semitones the note may drift from the middle before the view follows.
    pub margin: f64,
    pub damping: f64,
    /// Semitones the view moves at most in one step.
    pub max_step: f64,
}

impl Params {
    pub fn from_prefs(prefs: &openutau_core::util::preferences::SerializablePreferences) -> Self {
        Params {
            margin: prefs.playback_vertical_follow_margin,
            damping: prefs.playback_vertical_follow_damping,
            max_step: prefs.playback_vertical_follow_max_step,
        }
    }
}

/// The view's rows: its track offset, how many rows it shows, how far it scrolls and the
/// height of a row.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub track_offset: f64,
    pub viewport_tracks: f64,
    pub max_offset: f64,
    pub track_height: f64,
}

#[derive(Debug)]
pub struct VerticalFollow {
    target: Option<f64>,
    virtual_offset: f64,
    applied: f64,
}

impl Default for VerticalFollow {
    fn default() -> Self {
        VerticalFollow { target: None, virtual_offset: f64::NAN, applied: 0.0 }
    }
}

impl VerticalFollow {
    /// `ResetPlaybackVerticalFollow`.
    pub fn reset(&mut self) {
        *self = VerticalFollow::default();
    }

    /// One step `dt` seconds after the last, towards the note at `tone`. Returns the new track
    /// offset, or `None` to leave the view where it is.
    pub fn step(&mut self, tone: f64, view: View, params: &Params, dt: f64) -> Option<f64> {
        if view.viewport_tracks <= 0.0 {
            return None;
        }
        let note_track_pos = (MAX_TONE - 1) as f64 - (tone - 0.5);
        let center = view.track_offset + view.viewport_tracks * 0.5;
        if (note_track_pos - center).abs() > params.margin {
            self.target = Some((note_track_pos - view.viewport_tracks * 0.5).clamp(0.0, view.max_offset.max(0.0)));
        }
        let target = self.target?;
        if self.virtual_offset.is_nan() || view.track_offset != self.applied {
            self.virtual_offset = view.track_offset;
            self.applied = view.track_offset;
        }
        let alpha = 1.0 - (-params.damping * dt.clamp(0.0, MAX_DT)).exp();
        let delta = ((target - self.virtual_offset) * alpha).clamp(-params.max_step, params.max_step);
        if delta.abs() < 0.002 {
            return None;
        }
        let next = (self.virtual_offset + delta).clamp(0.0, view.max_offset.max(0.0));
        self.virtual_offset = next;
        let mut applied = next;
        if view.track_height > 0.0 && applied > 0.0 && applied < view.max_offset {
            applied = (applied * view.track_height).round() / view.track_height;
        }
        if (target - next).abs() < 0.05 {
            self.target = None;
        }
        if applied == view.track_offset {
            return None;
        }
        self.applied = applied;
        Some(applied)
    }
}

/// `FindPlaybackVerticalFollowNote`: the note under a tick of the part, or the next one once
/// the play position is close enough to it; `None` for a note far off its neighbours.
pub fn find_note(notes: &[UNote], tick: i32, resolution: i32) -> Option<usize> {
    let (mut low, mut high) = (0isize, notes.len() as isize - 1);
    let mut next = None;
    while low <= high {
        let mid = low + (high - low) / 2;
        let note = &notes[mid as usize];
        if tick < note.left_bound() {
            next = Some(mid as usize);
            high = mid - 1;
        } else if tick >= note.right_bound() {
            low = mid + 1;
        } else {
            return (!is_outlier(notes, mid as usize)).then_some(mid as usize);
        }
    }
    let next = next?;
    if tick < preparation_tick(notes, next, resolution) || is_outlier(notes, next) {
        return None;
    }
    Some(next)
}

/// `IsVerticalFollowOutlier`: an octave or more from the median of up to six neighbours.
fn is_outlier(notes: &[UNote], index: usize) -> bool {
    let mut surrounding: Vec<i32> = notes[..index].iter().rev().take(3).map(|n| n.tone).collect();
    let room = 6 - surrounding.len();
    surrounding.extend(notes[index + 1..].iter().take(room).map(|n| n.tone));
    if surrounding.is_empty() {
        return false;
    }
    surrounding.sort_unstable();
    (notes[index].tone - surrounding[surrounding.len() / 2]).abs() > OUTLIER_THRESHOLD
}

/// `GetVerticalFollowPreparationTick`.
fn preparation_tick(notes: &[UNote], index: usize, resolution: i32) -> i32 {
    let note = &notes[index];
    let min_lead = (resolution / 4).max(1);
    let max_lead = min_lead.max(resolution * 2);
    let prep_tick = note.position - note.duration.clamp(min_lead, max_lead);
    match index.checked_sub(1) {
        Some(prev) => prep_tick.max(notes[prev].right_bound()),
        None => prep_tick,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openutau_core::ustx::UProject;

    fn view(track_offset: f64) -> View {
        View { track_offset, viewport_tracks: 20.0, max_offset: MAX_TONE as f64 - 20.0, track_height: 22.0 }
    }

    const PARAMS: Params = Params { margin: 1.5, damping: 3.0, max_step: 1.5 };

    #[test]
    fn a_note_within_the_margin_does_not_move_the_view() {
        let mut follow = VerticalFollow::default();
        // The middle row of an offset of 50 is 60, so tone (107 - 60) + 0.5 sits on it.
        let tone = (MAX_TONE - 1) as f64 - 60.0 + 0.5 + 1.0;
        assert_eq!(follow.step(tone, view(50.0), &PARAMS, 0.05), None);
    }

    #[test]
    fn one_step_moves_at_most_the_max_step() {
        let mut follow = VerticalFollow::default();
        let tone = 20.0;
        let next = follow.step(tone, view(10.0), &PARAMS, 0.05).unwrap();
        assert!(next - 10.0 <= PARAMS.max_step + 1.0 / 22.0);
        assert!(next > 10.0);
    }

    #[test]
    fn an_octave_jump_is_not_followed() {
        let mut project = UProject::default();
        let notes: Vec<UNote> = [(60, 0), (62, 480), (84, 960), (64, 1440)]
            .into_iter()
            .map(|(tone, position)| project.create_note_at(tone, position, 480))
            .collect();
        assert_eq!(find_note(&notes, 500, 480), Some(1));
        assert_eq!(find_note(&notes, 1000, 480), None);
        assert_eq!(find_note(&notes, 1500, 480), Some(3));
    }
}
