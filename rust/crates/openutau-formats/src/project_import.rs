//! The score layout CeVIO (`Ccs.cs`) and VoiSona (`Tssln.cs`) share: clocks at twice the tick rate,
//! octaves counted from -1 and "ー" for a prolonged sound.

use openutau_core::ustx::{UNote, UProject, UTempo, UTimeSignature};

pub(crate) const TICK_RATE: f64 = 2.0;
const OCTAVE_OFFSET: i32 = -1;
const PROLONGED_SOUND_MARK: &str = "ー";

pub(crate) fn parse_note(project: &UProject, pitch_step: i32, pitch_octave: i32, clock: i32, duration: i32, lyric: &str) -> UNote {
    let tone = pitch_step + (pitch_octave - OCTAVE_OFFSET) * 12;
    let start = (clock as f64 / TICK_RATE) as i32;
    let duration = ((duration as f64 / TICK_RATE) as i32).max(1);
    let mut note = project.create_note_at(tone, start, duration);
    note.lyric = if lyric == PROLONGED_SOUND_MARK { "-".into() } else { lyric.into() };
    note
}

/// Adds a signature at `tick`, counting whole bars of the previous signature since the last one.
pub(crate) fn push_time_signature(time_signatures: &mut Vec<UTimeSignature>, prev_tick: &mut i32, tick: i32, numerator: i32, denominator: i32) {
    let last = *time_signatures.last().expect("starts with 4/4");
    let ticks_in_measure = (480 * 4 * last.beat_per_bar).checked_div(last.beat_unit).unwrap_or(0).max(1);
    let measure_diff = (tick - *prev_tick) / ticks_in_measure;
    time_signatures.push(UTimeSignature::new(last.bar_position + measure_diff, numerator, denominator));
    *prev_tick = tick;
}

/// Tempos of all tracks by position, the first one at each position kept.
pub(crate) fn merge_tempos(project: &mut UProject, mut tempos: Vec<UTempo>) {
    if tempos.is_empty() {
        return;
    }
    tempos.sort_by_key(|t| t.position);
    tempos.dedup_by_key(|t| t.position);
    project.tempos = tempos;
}

/// Signatures of all tracks by bar, the first one at each bar kept.
pub(crate) fn merge_time_signatures(project: &mut UProject, mut time_signatures: Vec<UTimeSignature>) {
    if time_signatures.is_empty() {
        return;
    }
    time_signatures.sort_by_key(|t| t.bar_position);
    time_signatures.dedup_by_key(|t| t.bar_position);
    project.time_signatures = time_signatures;
}
