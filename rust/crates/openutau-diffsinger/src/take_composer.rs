//! Port of `DiffSinger/DiffSingerTakeComposer.cs`: the frame math of take compositing, which
//! frames changed, how the old and new results blend, and how tick ranges map to frames.

use openutau_core::util::TimeAxis;

use crate::take::TakeCondition;
use crate::variance_patch::{build_changed_frame_mask, build_changed_frame_mask_by_frame};

/// Below this two floats are the same conditioning.
pub const CONDITION_EPSILON: f32 = 1e-4;
/// f0 is in Hz.
pub const F0_EPSILON: f32 = 1e-3;

pub fn epsilon_for(condition_name: &str) -> f32 {
    if condition_name == "f0" {
        F0_EPSILON
    } else {
        CONDITION_EPSILON
    }
}

/// Frames whose acoustic conditioning differs from the take's. The conditions must have passed
/// `DiffSingerTake::is_compatible`.
pub fn diff_conditions(previous: &[TakeCondition], current: &[TakeCondition], total_frames: usize) -> Vec<bool> {
    let mut changed = vec![false; total_frames];
    for (a, b) in previous.iter().zip(current) {
        let epsilon = epsilon_for(&a.name);
        let mask = if a.values_per_frame <= 1 {
            build_changed_frame_mask(&a.values, &b.values, epsilon)
        } else {
            build_changed_frame_mask_by_frame(&a.values, &b.values, total_frames, epsilon)
        };
        for (c, m) in changed.iter_mut().zip(mask) {
            *c |= m;
        }
    }
    changed
}

/// Per-frame "use the new take" weights: changed frames are 1, and a linear ramp of
/// `fade_frames` on each side cross-fades into the old take.
pub fn build_weights(changed: &[bool], fade_frames: usize, total_frames: usize) -> Vec<f32> {
    let mut weights: Vec<f32> = (0..total_frames).map(|i| if changed.get(i) == Some(&true) { 1.0 } else { 0.0 }).collect();
    if fade_frames == 0 {
        return weights;
    }
    let mut index = 0;
    while index < total_frames {
        if weights[index] < 1.0 {
            index += 1;
            continue;
        }
        let start = index;
        while index < total_frames && weights[index] >= 1.0 {
            index += 1;
        }
        let end = index;
        for k in 1..=fade_frames {
            let w = 1.0 - k as f32 / fade_frames as f32;
            if let Some(left) = start.checked_sub(k) {
                weights[left] = weights[left].max(w);
            }
            let right = end - 1 + k;
            if right < total_frames {
                weights[right] = weights[right].max(w);
            }
        }
    }
    weights
}

/// Protected frames keep the old take, and the cross-fade ramps out of them on both sides.
pub fn apply_protect(weights: &mut [f32], ranges: &[(usize, usize)], fade_frames: usize) {
    let total_frames = weights.len();
    for &(raw_start, raw_end) in ranges {
        let start = raw_start.min(total_frames);
        let end = raw_end.min(total_frames);
        for w in &mut weights[start..end.max(start)] {
            *w = 0.0;
        }
        for k in 0..fade_frames {
            let w = k as f32 / fade_frames as f32;
            if let Some(left) = start.checked_sub(1 + k) {
                weights[left] = weights[left].min(w);
            }
            let right = end + k;
            if right < total_frames {
                weights[right] = weights[right].min(w);
            }
        }
    }
}

pub fn is_all_old(weights: &[f32]) -> bool {
    weights.iter().all(|&w| w <= 0.0)
}

pub fn is_all_new(weights: &[f32]) -> bool {
    weights.iter().all(|&w| w >= 1.0)
}

pub fn blend_mel(previous: &[f32], current: &[f32], weights: &[f32], total_frames: usize, bins: usize) -> Vec<f32> {
    if weights.len() != total_frames {
        return current.to_vec();
    }
    let mut result = vec![0f32; total_frames * bins];
    for (t, &w) in weights.iter().enumerate() {
        let frame = t * bins..(t + 1) * bins;
        if w <= 0.0 {
            result[frame.clone()].copy_from_slice(&previous[frame]);
        } else if w >= 1.0 {
            result[frame.clone()].copy_from_slice(&current[frame]);
        } else {
            let inv = 1.0 - w;
            for c in frame {
                result[c] = previous[c] * inv + current[c] * w;
            }
        }
    }
    result
}

/// Blends in log frequency so the cross-fade does not bend the pitch.
pub fn blend_f0(previous: &[f32], current: &[f32], weights: &[f32], total_frames: usize) -> Vec<f32> {
    if weights.len() != total_frames || previous.len() != total_frames || current.len() != total_frames {
        return current.to_vec();
    }
    weights
        .iter()
        .enumerate()
        .map(|(t, &w)| {
            if w <= 0.0 {
                previous[t]
            } else if w >= 1.0 {
                current[t]
            } else {
                let a = (previous[t].max(1e-3) as f64).ln();
                let b = (current[t].max(1e-3) as f64).ln();
                (a + (b - a) * w as f64).exp() as f32
            }
        })
        .collect()
}

/// Absolute tick ranges on this phrase's frame grid, clipped to it.
pub fn to_frame_ranges(
    tick_ranges: &[(i32, i32)],
    axis: &TimeAxis,
    phrase_start_ms: f64,
    frame_ms: f32,
    total_frames: usize,
) -> Vec<(usize, usize)> {
    if frame_ms <= 0.0 {
        return Vec::new();
    }
    let frame_of = |tick: i32| {
        let frame = ((axis.tick_pos_to_ms_pos(tick as f64) - phrase_start_ms) / frame_ms as f64).round_ties_even() as i64;
        frame.clamp(0, total_frames as i64) as usize
    };
    tick_ranges
        .iter()
        .filter(|(start, end)| end > start)
        .map(|&(start, end)| (frame_of(start), frame_of(end)))
        .filter(|(start, end)| end > start)
        .collect()
}

/// The conditioning that actually produced each frame of a composed take: the current values
/// where the new render is heard, the previous take's elsewhere.
pub fn compose_conditions(previous: &[TakeCondition], current: Vec<TakeCondition>, weights: &[f32]) -> Vec<TakeCondition> {
    current
        .into_iter()
        .zip(previous)
        .map(|(mut current, prior)| {
            let n = current.values_per_frame;
            for (frame, &w) in weights.iter().enumerate() {
                if w <= 0.0 {
                    let range = frame * n..(frame + 1) * n;
                    current.values[range.clone()].copy_from_slice(&prior.values[range]);
                }
            }
            current
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond(name: &str, values: &[f32], per_frame: usize) -> TakeCondition {
        TakeCondition::new(name, values.to_vec(), per_frame)
    }

    #[test]
    fn only_frames_with_changed_conditioning_are_marked() {
        let previous = [cond("f0", &[440.0, 440.0, 440.0, 440.0], 1), cond("spk_embed", &[0.0; 8], 2)];
        let mut embed = [0.0f32; 8];
        embed[6] = 0.5;
        let current = [cond("f0", &[440.0, 440.0005, 441.0, 440.0], 1), cond("spk_embed", &embed, 2)];

        assert_eq!(diff_conditions(&previous, &current, 4), vec![false, false, true, true]);
    }

    #[test]
    fn weights_ramp_out_of_changed_frames() {
        let changed = [false, false, false, true, false, false, false];

        assert_eq!(build_weights(&changed, 2, 7), vec![0.0, 0.0, 0.5, 1.0, 0.5, 0.0, 0.0]);
        assert_eq!(build_weights(&changed, 0, 7), vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn protected_frames_keep_the_old_take_and_ramp_back_in() {
        let mut weights = vec![1.0; 8];
        apply_protect(&mut weights, &[(3, 5)], 2);

        assert_eq!(weights, vec![1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0]);
        assert!(!is_all_old(&weights));
        assert!(!is_all_new(&weights));
    }

    #[test]
    fn untouched_frames_are_bit_identical_after_blending() {
        let previous: Vec<f32> = (0..12).map(|v| v as f32 * 0.1).collect();
        let current: Vec<f32> = (0..12).map(|v| 100.0 + v as f32).collect();
        let weights = [0.0, 0.5, 1.0, 0.0];

        let mel = blend_mel(&previous, &current, &weights, 4, 3);

        assert_eq!(&mel[0..3], &previous[0..3]);
        assert_eq!(&mel[6..9], &current[6..9]);
        assert_eq!(&mel[9..12], &previous[9..12]);
        assert_eq!(mel[3], previous[3] * 0.5 + current[3] * 0.5);
        let f0 = blend_f0(&[100.0, 100.0, 100.0, 100.0], &[400.0, 400.0, 400.0, 400.0], &weights, 4);
        assert_eq!(f0[0], 100.0);
        assert!((f0[1] - 200.0).abs() < 1e-3);
        assert_eq!(f0[2], 400.0);
    }

    #[test]
    fn tick_ranges_map_onto_the_frame_grid() {
        // 120 bpm, 480 ppq: 480 ticks are 500 ms; 10 ms frames starting at 0 ms.
        let axis = TimeAxis::default();
        let ranges = to_frame_ranges(&[(0, 480), (960, 960), (4800, 9600)], &axis, 0.0, 10.0, 100);

        assert_eq!(ranges, vec![(0, 50)]);
    }

    #[test]
    fn composed_conditions_follow_the_audio_that_is_heard() {
        let previous = [cond("f0", &[1.0, 2.0, 3.0], 1)];
        let current = vec![cond("f0", &[9.0, 9.0, 9.0], 1)];

        assert_eq!(compose_conditions(&previous, current, &[0.0, 0.5, 1.0])[0].values, vec![1.0, 9.0, 9.0]);
    }
}
