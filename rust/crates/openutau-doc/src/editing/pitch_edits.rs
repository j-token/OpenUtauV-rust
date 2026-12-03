//! UtauV's `RandomPitchDeviation`, `BakePointsToPITD` and `SimplifyPitchPoints`
//! (OpenUtau.Core/Editing/NoteBatchEdits.cs).

use openutau_core::ustx::{abbr, NoteId, PartId, PitchPoint, PitchPointShape, UCurve, UPitch, UProject, UVibrato, ValidateOptions};
use openutau_core::util::simplex_noise::{DotNetRandom, SimplexNoise};

use super::{note_of, part_of, target_notes, BatchEdit};
use crate::commands::{note_mut, part_options, voice_part_mut, SetCurveCommand, SetPitchPointsCommand};
use crate::{DocManager, UCommand};

const BATCH_NOTE: &str = "command.batch.note";

fn curve_default(project: &UProject, abbr: &str) -> i32 {
    project.expressions.get(abbr).map_or(0, |d| d.default_value as i32)
}

pub struct RandomPitchDeviation {
    pub noise_scale: f32,
    pub noise_frequency: f32,
    /// The seed of the `Random` the octave seeds come from; the original's is unseeded.
    pub seed: i32,
}

impl RandomPitchDeviation {
    pub fn new(noise_scale: f32, noise_frequency: f32) -> Self {
        RandomPitchDeviation { noise_scale, noise_frequency, seed: openutau_core::ustx::project::random_non_negative_i32() }
    }

    const NUM_OCTAVES: i32 = 4;
    const BASE_SCALE: f32 = 0.25;
    const COARSE_FREQUENCY: f32 = 0.001;

    /// The pitch deviation each tick of a note `num_samples` long gets added.
    fn deviations(&self, random: &mut DotNetRandom, num_samples: usize) -> Vec<i32> {
        let mut seed = random.next();
        let mut noise_sum = vec![0f32; num_samples];
        let highest_value = 510.0 * (1.0 - 0.5f64.powi(Self::NUM_OCTAVES) as f32);
        for i in 0..Self::NUM_OCTAVES {
            let noise = SimplexNoise::new(seed);
            let octave_influence = 2f64.powi(i) as f32;
            let octave_frequency = (Self::COARSE_FREQUENCY * self.noise_frequency) * (4.0 * octave_influence);
            for (sum, value) in noise_sum.iter_mut().zip(noise.calc_1d(num_samples, octave_frequency)) {
                *sum += value / octave_influence;
            }
            seed = random.next();
        }
        noise_sum
            .iter()
            .map(|sum| {
                let noise_value = (sum - (highest_value / 2.0)) * Self::BASE_SCALE;
                (noise_value * self.noise_scale).round_ties_even() as i32
            })
            .collect()
    }
}

impl BatchEdit for RandomPitchDeviation {
    fn name(&self) -> &str {
        "pianoroll.menu.notes.randompitd"
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        if selected_notes.is_empty() {
            return;
        }
        doc.start_undo_group(Some(BATCH_NOTE), true);
        let mut random = DotNetRandom::new(self.seed);
        let default_value = curve_default(doc.project(), abbr::PITD);
        for &id in selected_notes {
            let Some(note) = note_of(doc, part_id, id) else {
                continue;
            };
            let start = note.position;
            for (i, deviation) in self.deviations(&mut random, note.duration.max(0) as usize).into_iter().enumerate() {
                let x = start + i as i32;
                let current = part_of(doc, part_id).and_then(|p| p.curve(abbr::PITD)).map_or(default_value, |c| c.sample(x, default_value));
                let command = SetCurveCommand::new(doc.project(), part_id, abbr::PITD, x, current + deviation, x, 0, false);
                doc.execute(Box::new(command));
            }
        }
        doc.end_undo_group();
    }
}

/// `BakePointsToPITD.TransferPitchToPitdCommand`: the notes get a flat curve and no vibrato, and
/// the pitch and dynamics curves get what they drew.
pub struct TransferPitchToPitdCommand {
    part_id: PartId,
    notes: Vec<(NoteId, UPitch, UVibrato)>,
    old_pitd: (Vec<i32>, Vec<i32>),
    new_pitd: (Vec<i32>, Vec<i32>),
    old_dyn: Option<(Vec<i32>, Vec<i32>)>,
    new_dyn: Option<(Vec<i32>, Vec<i32>)>,
}

fn set_curve(project: &mut UProject, part_id: PartId, abbr: &str, points: &(Vec<i32>, Vec<i32>)) {
    let Some(part) = voice_part_mut(project, part_id) else {
        return;
    };
    if part.curve(abbr).is_none() {
        part.curves.push(UCurve::new(abbr));
    }
    if let Some(curve) = part.curve_mut(abbr) {
        curve.xs = points.0.clone();
        curve.ys = points.1.clone();
    }
}

impl UCommand for TransferPitchToPitdCommand {
    fn execute(&mut self, project: &mut UProject) {
        for (id, _, _) in &self.notes {
            if let Some(note) = note_mut(project, self.part_id, *id) {
                note.pitch.data = vec![PitchPoint::new(-25.0, 0.0, PitchPointShape::Io), PitchPoint::new(0.0, 0.0, PitchPointShape::Io)];
                note.vibrato.set_length(0.0);
                note.vibrato.set_depth(0.0);
                note.vibrato.set_vol_link(0.0);
            }
        }
        set_curve(project, self.part_id, abbr::PITD, &self.new_pitd);
        if let Some(points) = &self.new_dyn {
            set_curve(project, self.part_id, abbr::DYN, points);
        }
    }
    fn unexecute(&mut self, project: &mut UProject) {
        for (id, pitch, vibrato) in &self.notes {
            if let Some(note) = note_mut(project, self.part_id, *id) {
                note.pitch.data = pitch.data.clone();
                note.vibrato = *vibrato;
            }
        }
        set_curve(project, self.part_id, abbr::PITD, &self.old_pitd);
        if let Some(points) = &self.old_dyn {
            set_curve(project, self.part_id, abbr::DYN, points);
        }
    }
    fn validate_options(&self) -> ValidateOptions {
        part_options(self.part_id)
    }
    fn part_id(&self) -> Option<PartId> {
        Some(self.part_id)
    }
    fn description(&self) -> String {
        "pianoroll.menu.notes.bakpointstopitd".into()
    }
}

pub struct BakePointsToPitd;

/// `GetShapeWeight`; a spline segment counts as linear.
fn shape_weight(t: f64, shape: PitchPointShape) -> f64 {
    use std::f64::consts::PI;
    match shape {
        PitchPointShape::I => 1.0 - (t * PI / 2.0).cos(),
        PitchPointShape::O => (t * PI / 2.0).sin(),
        PitchPointShape::Io => 0.5 * (1.0 - (t * PI).cos()),
        PitchPointShape::L | PitchPointShape::Sp => t,
    }
}

fn sorted_distinct(xs: Vec<i32>, ys: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
    let mut points: Vec<(i32, i32)> = xs.into_iter().zip(ys).collect();
    points.sort_by_key(|p| p.0);
    points.dedup_by_key(|p| p.0);
    points.into_iter().unzip()
}

impl BatchEdit for BakePointsToPitd {
    fn name(&self) -> &str {
        "pianoroll.menu.notes.bakpointstopitd"
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        let notes = target_notes(doc, part_id, selected_notes);
        let project = doc.project();
        let Some(part) = part_of(doc, part_id) else {
            return;
        };
        if notes.is_empty() || !project.expressions.contains_key(abbr::PITD) {
            return;
        }
        let has_dyn = part.curve(abbr::DYN).is_some() || project.expressions.contains_key(abbr::DYN);
        let empty = (Vec::new(), Vec::new());
        let points = |abbr: &str| part.curve(abbr).map_or(empty.clone(), |c| (c.xs.clone(), c.ys.clone()));
        let old_pitd = points(abbr::PITD);
        let old_dyn = has_dyn.then(|| points(abbr::DYN));
        let dyn_default = curve_default(project, abbr::DYN);
        let dyn_sample = |x: i32| part.curve(abbr::DYN).map_or(dyn_default, |c| c.sample(x, dyn_default));
        let (mut pitd_xs, mut pitd_ys) = old_pitd.clone();
        let (mut dyn_xs, mut dyn_ys) = old_dyn.clone().unwrap_or_default();
        let axis = &project.time_axis;
        let mut saved = Vec::new();

        for id in notes {
            let Some(note) = part.notes.iter().find(|n| n.id == id) else {
                continue;
            };
            saved.push((id, note.pitch.clone(), note.vibrato));
            // The original reads the part-relative note position as an absolute tick.
            let note_start_ms = axis.tick_pos_to_ms_pos(note.position as f64);
            let note_end_ms = axis.tick_pos_to_ms_pos((note.position + note.duration) as f64);
            let note_ms = note_end_ms - note_start_ms;
            let mut min_ms = -40f32;
            let mut max_ms = note_ms as f32 + 40.0;
            if let Some(min) = note.pitch.data.iter().map(|p| p.x).reduce(f32::min) {
                min_ms = min_ms.min(min);
            }
            if let Some(max) = note.pitch.data.iter().map(|p| p.x).reduce(f32::max) {
                max_ms = max_ms.max(max);
            }
            let start_tick = axis.ms_pos_to_tick_pos(note_start_ms + min_ms as f64);
            let end_tick = axis.ms_pos_to_tick_pos(note_start_ms + max_ms as f64);

            let vibrato = &note.vibrato;
            let v_length_ms = note_ms * (vibrato.length() as f64 / 100.0);
            let v_start_ms = note_ms - v_length_ms;
            let has_vol_link = has_dyn && vibrato.length() > 0.0 && vibrato.vol_link() != 0.0;

            let in_range = |x: &i32| *x >= start_tick && *x <= end_tick;
            let keep: Vec<bool> = pitd_xs.iter().map(|x| !in_range(x)).collect();
            let mut k = keep.iter();
            pitd_ys.retain(|_| *k.next().unwrap());
            pitd_xs.retain(|x| !in_range(x));
            if has_vol_link {
                let keep: Vec<bool> = dyn_xs.iter().map(|x| !in_range(x)).collect();
                let mut k = keep.iter();
                dyn_ys.retain(|_| *k.next().unwrap());
                dyn_xs.retain(|x| !in_range(x));
            }

            let mut sorted = note.pitch.data.clone();
            sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
            let prev = part.notes.iter().rfind(|n| n.position < note.position);
            for t in start_tick..=end_tick {
                let current_ms = axis.tick_pos_to_ms_pos(t as f64) - note_start_ms;
                let mut current_y = 0f32;
                if sorted.len() > 1 {
                    let (first, last) = (sorted[0], sorted[sorted.len() - 1]);
                    if current_ms <= first.x as f64 {
                        current_y = first.y;
                    } else if current_ms >= last.x as f64 {
                        current_y = last.y;
                    } else if let Some(pair) = sorted.windows(2).find(|w| current_ms >= w[0].x as f64 && current_ms <= w[1].x as f64) {
                        let (p1, p2) = (pair[0], pair[1]);
                        let ratio = (current_ms - p1.x as f64) / (p2.x - p1.x) as f64;
                        current_y = (p1.y as f64 + (p2.y - p1.y) as f64 * shape_weight(ratio, p1.shape)) as f32;
                    }
                }
                let mut pitch_cents = current_y * 10.0;
                if current_ms < 0.0 {
                    if let Some(prev) = prev {
                        let diff_cents = (note.tone - prev.tone) as f32 * 100.0;
                        if current_ms <= -25.0 {
                            pitch_cents += diff_cents;
                        } else {
                            let ratio = (current_ms - -25.0) / 25.0;
                            let weight = 0.5 * (1.0 - (ratio * std::f64::consts::PI).cos());
                            pitch_cents += diff_cents * (1.0 - weight) as f32;
                        }
                    }
                }
                let mut vibrato_cents = 0f32;
                let mut dyn_vibrato = 0f32;
                if vibrato.length() > 0.0 && vibrato.period() > 0.0 && current_ms >= v_start_ms && current_ms <= note_ms {
                    let vt = current_ms - v_start_ms;
                    let mut env = 1.0;
                    let in_ms = v_length_ms * (vibrato.fade_in() as f64 / 100.0);
                    let out_ms = v_length_ms * (vibrato.fade_out() as f64 / 100.0);
                    if in_ms > 0.0 && vt < in_ms {
                        env = vt / in_ms;
                    } else if out_ms > 0.0 && vt > v_length_ms - out_ms {
                        env = (v_length_ms - vt) / out_ms;
                    }
                    let phase_offset = 2.0 * std::f64::consts::PI * (vibrato.shift() as f64 / 100.0);
                    let pure_sine = env * (2.0 * std::f64::consts::PI * (vt / vibrato.period() as f64) + phase_offset).sin();
                    let depth = vibrato.depth() as f64;
                    vibrato_cents = (depth * pure_sine + env * depth * (vibrato.drift() as f64 / 100.0)) as f32;
                    if has_vol_link {
                        dyn_vibrato = (vibrato.vol_link() as f64 * pure_sine * 0.6) as f32;
                    }
                }
                pitd_xs.push(t);
                pitd_ys.push((pitch_cents + vibrato_cents).round_ties_even() as i32);
                if has_vol_link {
                    dyn_xs.push(t);
                    dyn_ys.push((dyn_sample(t) as f32 + dyn_vibrato).round_ties_even() as i32);
                }
            }
        }

        let command = TransferPitchToPitdCommand {
            part_id,
            notes: saved,
            old_pitd,
            new_pitd: sorted_distinct(pitd_xs, pitd_ys),
            new_dyn: has_dyn.then(|| sorted_distinct(dyn_xs, dyn_ys)),
            old_dyn,
        };
        doc.start_undo_group(Some("command.batch.transfer_pitch_to_pitd"), true);
        doc.execute(Box::new(command));
        doc.end_undo_group();
    }
}

pub struct SimplifyPitchPoints;

const SIMPLIFY_EPSILON: f32 = 2.0;

/// `SimplifyDP`: Douglas-Peucker on the y distance to the chord.
fn simplify_dp(points: &[PitchPoint], epsilon: f32) -> Vec<PitchPoint> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let (first, last) = (points[0], points[points.len() - 1]);
    let (x1, y1, x2, y2) = (first.x, first.y, last.x, last.y);
    let mut max_error = 0f64;
    let mut max_index = 0;
    for (i, point) in points.iter().enumerate().take(points.len() - 1).skip(1) {
        let y_int = if x2 == x1 { y1 } else { y1 + (point.x - x1) * (y2 - y1) / (x2 - x1) };
        let error = (point.y - y_int).abs() as f64;
        if error > max_error {
            max_error = error;
            max_index = i;
        }
    }
    if max_error > epsilon as f64 {
        let mut left = simplify_dp(&points[..=max_index], epsilon);
        let right = simplify_dp(&points[max_index..], epsilon);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![first, last]
    }
}

impl BatchEdit for SimplifyPitchPoints {
    fn name(&self) -> &str {
        "pianoroll.menu.notes.simplifypitchpoints"
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        let mut pending: Vec<(NoteId, Vec<PitchPoint>)> = Vec::new();
        for id in target_notes(doc, part_id, selected_notes) {
            let Some(note) = note_of(doc, part_id, id) else {
                continue;
            };
            if note.pitch.data.len() > 2 {
                let points = simplify_dp(&note.pitch.data, SIMPLIFY_EPSILON);
                if points.len() < note.pitch.data.len() {
                    pending.push((id, points));
                }
            }
        }
        if pending.is_empty() {
            return;
        }
        doc.start_undo_group(Some("command.batch.simplify_pitch"), true);
        for (id, points) in pending {
            // Reset, add each point as SineInOut, then delete the two reset points.
            let data = points.into_iter().map(|p| PitchPoint::new(p.x, p.y, PitchPointShape::Io)).collect();
            let command = SetPitchPointsCommand::new(doc.project(), part_id, vec![id], UPitch { data, snap_first: true });
            doc.execute(Box::new(command));
        }
        doc.end_undo_group();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deviations_match_csharp_for_a_seeded_random() {
        let edit = RandomPitchDeviation { noise_scale: 1.3, noise_frequency: 2.0, seed: 7 };
        let values = edit.deviations(&mut DotNetRandom::new(7), 200);
        let sampled: Vec<i32> = values.iter().step_by(25).copied().collect();
        assert_eq!(sampled, [0, 10, 16, 34, 13, 0, -13, -23]);
    }

    #[test]
    fn a_straight_run_of_points_simplifies_to_its_ends() {
        let p = |x: f32, y: f32| PitchPoint::new(x, y, PitchPointShape::L);
        let points = [p(0.0, 0.0), p(10.0, 1.0), p(20.0, 2.0), p(30.0, 10.0)];
        let simplified = simplify_dp(&points, SIMPLIFY_EPSILON);
        let xs: Vec<f32> = simplified.iter().map(|p| p.x).collect();
        assert_eq!(xs, [0.0, 20.0, 30.0]);
        let flat = [p(0.0, 0.0), p(10.0, 1.0), p(20.0, 0.5), p(30.0, 0.0)];
        assert_eq!(simplify_dp(&flat, SIMPLIFY_EPSILON).len(), 2);
    }

    #[test]
    fn shape_weights_follow_the_original_easing() {
        assert_eq!(shape_weight(0.5, PitchPointShape::L), 0.5);
        assert!((shape_weight(0.5, PitchPointShape::Io) - 0.5).abs() < 1e-12);
        assert!((shape_weight(1.0, PitchPointShape::I) - 1.0).abs() < 1e-12);
        assert!((shape_weight(1.0, PitchPointShape::O) - 1.0).abs() < 1e-12);
    }
}
