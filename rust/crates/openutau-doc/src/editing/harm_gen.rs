//! UtauV's harmony generator (OpenUtau.Core/Editing/HarmGenEdit.cs).

use std::collections::HashSet;

use openutau_core::api;
use openutau_core::ustx::{abbr, NoteId, PartId, UNote, UPart, UProject, UTrack, UVoicePart};
use openutau_core::util::simplex_noise::DotNetRandom;

use super::{next_double, next_in, part_of, BatchEdit};
use crate::commands::{default_pitch, AddPartCommand, AddTrackCommand};
use crate::DocManager;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyMode {
    Major,
    Minor,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyEstimate {
    pub key_index: i32,
    pub mode: KeyMode,
    pub score: f64,
    pub confidence: f64,
}

const MAJOR_PROFILE: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 3.78, 2.14, 4.04, 2.0, 3.5];
const MINOR_PROFILE: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 2.53, 4.48, 2.42, 3.17, 2.35];

fn positive_mod(value: i32, divisor: i32) -> i32 {
    value.rem_euclid(divisor)
}

fn correlation(histogram: &[f64; 12], profile: &[f64; 12], key_index: usize) -> f64 {
    let histogram_mean = histogram.iter().sum::<f64>() / 12.0;
    let profile_mean = profile.iter().sum::<f64>() / 12.0;
    let (mut numerator, mut histogram_variance, mut profile_variance) = (0.0, 0.0, 0.0);
    for relative_pc in 0..12 {
        let h = histogram[(key_index + relative_pc) % 12] - histogram_mean;
        let p = profile[relative_pc] - profile_mean;
        numerator += h * p;
        histogram_variance += h * h;
        profile_variance += p * p;
    }
    let denominator = (histogram_variance * profile_variance).sqrt();
    if denominator > 1e-9 {
        numerator / denominator
    } else {
        0.0
    }
}

/// `HarmonyAnalysis.DetectKeys`: Krumhansl profiles, softmax confidences.
pub fn detect_keys(notes: impl IntoIterator<Item = (i32, i32)>, top_n: usize) -> Vec<KeyEstimate> {
    let mut histogram = [0f64; 12];
    for (tone, duration) in notes {
        histogram[positive_mod(tone, 12) as usize] += duration.max(1) as f64;
    }
    if histogram.iter().sum::<f64>() <= 0.0 {
        return Vec::new();
    }
    let mut scores = Vec::with_capacity(24);
    for key_index in 0..12 {
        scores.push((key_index as i32, KeyMode::Major, correlation(&histogram, &MAJOR_PROFILE, key_index)));
        scores.push((key_index as i32, KeyMode::Minor, correlation(&histogram, &MINOR_PROFILE, key_index)));
    }
    scores.sort_by(|a, b| b.2.total_cmp(&a.2));
    const TEMPERATURE: f64 = 8.0;
    let max_score = scores[0].2;
    let weights: Vec<f64> = scores.iter().map(|s| ((s.2 - max_score) * TEMPERATURE).exp()).collect();
    let total_weight: f64 = weights.iter().sum();
    let count = top_n.clamp(1, scores.len());
    scores
        .iter()
        .take(count)
        .enumerate()
        .map(|(i, &(key_index, mode, score))| KeyEstimate {
            key_index,
            mode,
            score,
            confidence: if total_weight > 0.0 { weights[i] / total_weight } else { 0.0 },
        })
        .collect()
}

/// The harmony dialog's settings (`HarmGenConfig`).
#[derive(Clone, Debug)]
pub struct HarmGenConfig {
    pub track_indexes: Vec<i32>,
    pub num_voices: i32,
    pub style_name: String,
    pub sustained_choir: bool,
    pub window_size_index: i32,
    pub use_manual_key: bool,
    pub manual_key_index: i32,
    pub manual_mode: KeyMode,
    pub blank_lyrics: bool,
    pub lyric_replacement: String,
    pub avoid_crossing: bool,
    pub ranges_relative: bool,
    pub use_default_ranges: bool,
    pub voice_ranges: Vec<(i32, i32)>,
    pub density_min_duration: i32,
    pub melisma_note_duration: i32,
    pub melisma_run_len: i32,
    pub humanize_timing: i32,
    pub humanize_velocity: i32,
    pub seed: i32,
    pub harmony_volume: f64,
    pub allow_sus: bool,
    pub allow_sevenths: bool,
    pub chord_confidence_threshold: f64,
    pub strong_beat_weight: f64,
    pub weak_beat_weight: f64,
    pub phonemizer_full_name: Option<String>,
}

impl Default for HarmGenConfig {
    fn default() -> Self {
        HarmGenConfig {
            track_indexes: Vec::new(),
            num_voices: 2,
            style_name: "Pop".into(),
            sustained_choir: false,
            window_size_index: 1,
            use_manual_key: false,
            manual_key_index: 0,
            manual_mode: KeyMode::Major,
            blank_lyrics: false,
            lyric_replacement: String::new(),
            avoid_crossing: true,
            ranges_relative: true,
            use_default_ranges: true,
            voice_ranges: Vec::new(),
            density_min_duration: 0,
            melisma_note_duration: 0,
            melisma_run_len: 4,
            humanize_timing: 0,
            humanize_velocity: 0,
            seed: 0,
            harmony_volume: -5.0,
            allow_sus: true,
            allow_sevenths: true,
            chord_confidence_threshold: 0.45,
            strong_beat_weight: 1.0,
            weak_beat_weight: 0.5,
            phonemizer_full_name: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct NoteEvent {
    pub tone: i32,
    pub duration: i32,
    pub abs_position: i32,
    pub part_id: PartId,
    pub part_duration: i32,
    pub note: UNote,
    pub note_index: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChordInfo {
    pub root: i32,
    pub quality: &'static str,
    pub tones: Vec<i32>,
}

#[derive(Clone, Debug)]
pub(crate) struct ChordWindow {
    pub start: i32,
    pub end: i32,
    pub chord: ChordInfo,
    pub confidence: f64,
    pub low_confidence: bool,
}

struct ChordCandidate {
    chord: ChordInfo,
    prior: f64,
}

#[derive(Debug)]
pub struct StyleProfile {
    pub name: &'static str,
    pub preferred_intervals: &'static [i32],
    pub movement_weight: f64,
    pub dissonance_weight: f64,
    pub chord_bonus: f64,
    pub scale_penalty: f64,
    pub jitter: f64,
    pub wide_interval_penalty: f64,
}

const STYLE_PROFILES: [StyleProfile; 4] = [
    StyleProfile {
        name: "Pop",
        preferred_intervals: &[3, 4, 7, 8, 9],
        movement_weight: 0.35,
        dissonance_weight: 2.2,
        chord_bonus: -1.2,
        scale_penalty: 0.4,
        jitter: 0.0,
        wide_interval_penalty: 0.6,
    },
    StyleProfile {
        name: "Choir",
        preferred_intervals: &[3, 4, 5, 7, 8, 9, 12],
        movement_weight: 0.25,
        dissonance_weight: 2.6,
        chord_bonus: -1.4,
        scale_penalty: 0.6,
        jitter: 0.0,
        wide_interval_penalty: 0.8,
    },
    StyleProfile {
        name: "Cinematic",
        preferred_intervals: &[7, 12, 19],
        movement_weight: 0.18,
        dissonance_weight: 1.8,
        chord_bonus: -1.0,
        scale_penalty: 0.5,
        jitter: 0.0,
        wide_interval_penalty: 0.4,
    },
    StyleProfile {
        name: "Randomized Human",
        preferred_intervals: &[3, 4, 7, 8, 9],
        movement_weight: 0.35,
        dissonance_weight: 2.1,
        chord_bonus: -1.1,
        scale_penalty: 0.4,
        jitter: 0.6,
        wide_interval_penalty: 0.6,
    },
];

pub fn style_profile(name: &str) -> Option<&'static StyleProfile> {
    STYLE_PROFILES.iter().find(|p| p.name == name)
}

/// The style names the dialog offers, in the original's order.
pub fn style_names() -> Vec<&'static str> {
    STYLE_PROFILES.iter().map(|p| p.name).collect()
}

pub(crate) struct HarmonyConfig {
    pub num_voices: usize,
    pub style: &'static StyleProfile,
    pub key_index: i32,
    pub mode: KeyMode,
    pub scale_pcs: Vec<i32>,
    pub ticks_per_beat: i32,
    pub beats_per_bar: i32,
    pub beat_unit: i32,
    pub avoid_crossing: bool,
    pub density_min_duration: i32,
    pub melisma_note_duration: i32,
    pub melisma_run_len: i32,
    pub blank_lyrics: bool,
    pub lyric_replacement: String,
    pub humanize_timing: i32,
    pub humanize_velocity: i32,
    pub seed: i32,
    pub ranges_relative: bool,
    pub voice_ranges: Vec<(i32, i32)>,
    pub strong_beat_weight: f64,
    pub weak_beat_weight: f64,
}

fn scale_pcs(key_index: i32, mode: KeyMode) -> Vec<i32> {
    let intervals: [i32; 7] = match mode {
        KeyMode::Minor => [0, 2, 3, 5, 7, 8, 10],
        KeyMode::Major => [0, 2, 4, 5, 7, 9, 11],
    };
    intervals.iter().map(|i| (key_index + i) % 12).collect()
}

fn tonic_chord_pcs(key_index: i32, mode: KeyMode) -> Vec<i32> {
    let intervals: [i32; 3] = if mode == KeyMode::Minor { [0, 3, 7] } else { [0, 4, 7] };
    intervals.iter().map(|i| positive_mod(key_index + i, 12)).collect()
}

fn strong_beat_factor(position: i32, ticks_per_beat: i32, beats_per_bar: i32, beat_unit: i32) -> f64 {
    let beat_ticks = (ticks_per_beat as f64 * (4.0 / beat_unit as f64)) as i32;
    let bar_ticks = beat_ticks * beats_per_bar;
    if bar_ticks > 0 && positive_mod(position, bar_ticks) == 0 {
        return 1.0;
    }
    if beat_ticks > 0 && positive_mod(position, beat_ticks) == 0 {
        return 0.7;
    }
    0.4
}

#[allow(clippy::too_many_arguments)]
fn add_chord_candidate(
    candidates: &mut Vec<ChordCandidate>,
    root: i32,
    quality: &'static str,
    intervals: &[i32],
    scale: &[i32],
    key_index: i32,
    mode: KeyMode,
    strict_diatonic: bool,
) {
    let tones: Vec<i32> = intervals.iter().map(|i| positive_mod(root + i, 12)).collect();
    let mut diatonic = tones.iter().all(|t| scale.contains(t)) && scale.contains(&root);
    let minor_dominant = mode == KeyMode::Minor && root == positive_mod(key_index + 7, 12) && (quality == "maj" || quality == "7");
    if minor_dominant {
        diatonic = true;
    }
    if strict_diatonic && !diatonic {
        return;
    }
    let mut prior = if diatonic { 0.40 } else { -0.90 };
    if root == key_index {
        prior += 0.15;
    }
    if root == positive_mod(key_index + 7, 12) {
        prior += 0.08;
    }
    if root == positive_mod(key_index + 5, 12) {
        prior += 0.06;
    }
    if quality.starts_with("sus") {
        prior -= 0.22;
    }
    if quality == "dim" || quality == "m7b5" {
        prior -= 0.18;
    }
    if quality.contains('7') {
        prior -= 0.04;
    }
    candidates.push(ChordCandidate { chord: ChordInfo { root, quality, tones }, prior });
}

fn chord_observation(candidates: &[ChordCandidate], hist: &[f64; 12], total: f64) -> Vec<f64> {
    if total <= 0.0 {
        return candidates.iter().map(|c| c.prior).collect();
    }
    candidates
        .iter()
        .map(|candidate| {
            let tones = &candidate.chord.tones;
            let chord_weight: f64 = tones.iter().map(|&pc| hist[pc as usize]).sum();
            let non_chord_weight = (total - chord_weight).max(0.0);
            let coverage = chord_weight / total;
            let mut score = coverage * 4.0 - (non_chord_weight / total) * 2.5 + candidate.prior;
            let root = candidate.chord.root;
            let third = tones.get(1).copied().unwrap_or(root);
            let fifth = tones.get(2).copied().unwrap_or(root);
            score += hist[root as usize] / total * 0.12;
            score += hist[third as usize] / total * 0.08;
            score += hist[fifth as usize] / total * 0.05;
            score
        })
        .collect()
}

fn initial_chord_prior(candidate: &ChordCandidate, key_index: i32) -> f64 {
    let chord = &candidate.chord;
    if chord.root == key_index && (chord.quality == "maj" || chord.quality == "min") {
        return 0.30;
    }
    if chord.root == positive_mod(key_index + 5, 12) {
        return 0.12;
    }
    if chord.root == positive_mod(key_index + 7, 12) {
        return 0.10;
    }
    0.0
}

fn transition_score(previous: &ChordCandidate, current: &ChordCandidate, key_index: i32) -> f64 {
    let (p, c) = (&previous.chord, &current.chord);
    if p.root == c.root && p.quality == c.quality {
        return 0.42;
    }
    let common_tones = p.tones.iter().filter(|t| c.tones.contains(t)).count();
    let root_distance = positive_mod(c.root - p.root, 12);
    let mut score = common_tones as f64 * 0.08 - 0.12;
    if root_distance == 5 || root_distance == 7 {
        score += 0.22;
    }
    if p.root == positive_mod(key_index + 7, 12) && c.root == key_index {
        score += 0.35;
    }
    if p.root == positive_mod(key_index + 2, 12) && c.root == positive_mod(key_index + 7, 12) {
        score += 0.18;
    }
    score
}

/// `EstimateChords`: per-window chord observations decoded with Viterbi.
#[allow(clippy::too_many_arguments)]
pub(crate) fn estimate_chords(
    notes: &[NoteEvent],
    key_index: i32,
    mode: KeyMode,
    window_ticks: i32,
    allow_sus: bool,
    allow_sevenths: bool,
    confidence_threshold: f64,
    strict_diatonic: bool,
    ticks_per_beat: i32,
    beats_per_bar: i32,
    beat_unit: i32,
    strong_beat_weight: f64,
    weak_beat_weight: f64,
) -> Vec<ChordWindow> {
    let mut windows = Vec::new();
    if notes.is_empty() || window_ticks <= 0 {
        return windows;
    }
    let min_start = notes.iter().map(|n| n.abs_position).min().unwrap();
    let max_end = notes.iter().map(|n| n.abs_position + n.duration).max().unwrap();
    let scale = scale_pcs(key_index, mode);

    let mut triads: Vec<(&'static str, &[i32])> = vec![("maj", &[0, 4, 7]), ("min", &[0, 3, 7]), ("dim", &[0, 3, 6])];
    if allow_sus {
        triads.push(("sus2", &[0, 2, 7]));
        triads.push(("sus4", &[0, 5, 7]));
    }
    let sevenths: [(&'static str, &[i32]); 4] =
        [("maj7", &[0, 4, 7, 11]), ("7", &[0, 4, 7, 10]), ("min7", &[0, 3, 7, 10]), ("m7b5", &[0, 3, 6, 10])];

    let mut candidates = Vec::new();
    for root in 0..12 {
        for (quality, intervals) in &triads {
            add_chord_candidate(&mut candidates, root, quality, intervals, &scale, key_index, mode, strict_diatonic);
        }
        if allow_sevenths {
            for (quality, intervals) in &sevenths {
                add_chord_candidate(&mut candidates, root, quality, intervals, &scale, key_index, mode, strict_diatonic);
            }
        }
    }
    if candidates.is_empty() {
        candidates.push(ChordCandidate { chord: ChordInfo { root: key_index, quality: "scale", tones: scale.clone() }, prior: 0.0 });
    }

    let first_window = (min_start as f64 / window_ticks as f64).floor() as i32 * window_ticks;
    let mut observations: Vec<Vec<f64>> = Vec::new();
    let mut start = first_window;
    while start < max_end {
        let end = start + window_ticks;
        let mut hist = [0f64; 12];
        let mut total = 0.0;
        for note in notes {
            let overlap = (note.abs_position + note.duration).min(end) - note.abs_position.max(start);
            if overlap <= 0 {
                continue;
            }
            let beat_factor = strong_beat_factor(note.abs_position, ticks_per_beat, beats_per_bar, beat_unit);
            let beat_weight = (weak_beat_weight + beat_factor * (strong_beat_weight - weak_beat_weight)).max(0.05);
            let weighted = overlap as f64 * beat_weight;
            hist[positive_mod(note.tone, 12) as usize] += weighted;
            total += weighted;
        }
        observations.push(chord_observation(&candidates, &hist, total));
        start += window_ticks;
    }
    if observations.is_empty() {
        return windows;
    }

    let (n, c) = (observations.len(), candidates.len());
    let mut dp = vec![vec![0f64; c]; n];
    let mut back = vec![vec![0i64; c]; n];
    for j in 0..c {
        dp[0][j] = observations[0][j] + initial_chord_prior(&candidates[j], key_index);
        back[0][j] = -1;
    }
    for w in 1..n {
        for j in 0..c {
            let mut best = f64::NEG_INFINITY;
            let mut best_previous = 0;
            for k in 0..c {
                let score = dp[w - 1][k] + transition_score(&candidates[k], &candidates[j], key_index);
                if score > best {
                    best = score;
                    best_previous = k;
                }
            }
            dp[w][j] = observations[w][j] + best;
            back[w][j] = best_previous as i64;
        }
    }
    let mut selected_index: i64 = 0;
    let mut final_score = f64::NEG_INFINITY;
    for j in 0..c {
        if dp[n - 1][j] > final_score {
            final_score = dp[n - 1][j];
            selected_index = j as i64;
        }
    }
    let mut selected = vec![0usize; n];
    for w in (0..n).rev() {
        selected[w] = selected_index as usize;
        selected_index = back[w][selected_index as usize];
        if selected_index < 0 {
            break;
        }
    }

    for (w, observation) in observations.iter().enumerate() {
        let start = first_window + w as i32 * window_ticks;
        let j = selected[w];
        let next_best = observation.iter().enumerate().filter(|(i, _)| *i != j).map(|(_, v)| *v).fold(f64::NEG_INFINITY, f64::max);
        let margin = observation[j] - next_best;
        let confidence = if margin == f64::NEG_INFINITY { 0.0 } else { 1.0 - (-margin.max(0.0)).exp() };
        windows.push(ChordWindow {
            start,
            end: start + window_ticks,
            chord: candidates[j].chord.clone(),
            confidence,
            low_confidence: confidence < confidence_threshold,
        });
    }
    windows
}

/// `BuildCandidates`: the pitches in range of the pitch classes, or every pitch in range.
pub(crate) fn build_candidates(candidate_pcs: &[i32], mut min_pitch: i32, mut max_pitch: i32) -> Vec<i32> {
    if min_pitch > max_pitch {
        std::mem::swap(&mut min_pitch, &mut max_pitch);
    }
    let candidates: Vec<i32> = (min_pitch..=max_pitch).filter(|p| candidate_pcs.contains(&positive_mod(*p, 12))).collect();
    if candidates.is_empty() {
        return (min_pitch..=max_pitch).collect();
    }
    candidates
}

pub(crate) fn interval_cost(interval: i32, style: &StyleProfile) -> f64 {
    let absolute = interval.abs();
    if style.preferred_intervals.contains(&absolute) {
        return 0.0;
    }
    let class = absolute % 12;
    if absolute > 12 && style.preferred_intervals.contains(&class) {
        return 0.2;
    }
    if class == 0 {
        return if absolute == 0 { 0.8 } else { 0.35 };
    }
    if matches!(class, 1 | 2 | 6 | 11) {
        return 2.5;
    }
    0.8
}

/// The voices from the lowest range center up, a stable sort as LINQ's `OrderBy`.
fn choose_voice_order(voice_ranges: &[(i32, i32)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..voice_ranges.len()).collect();
    let center = |i: usize| (voice_ranges[i].0 + voice_ranges[i].1) as f64 / 2.0;
    order.sort_by(|&a, &b| center(a).total_cmp(&center(b)));
    order
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Below,
    Above,
}

fn expected_side(range_min: i32, range_max: i32) -> Option<Side> {
    if range_max < 0 {
        return Some(Side::Below);
    }
    if range_min > 0 {
        return Some(Side::Above);
    }
    None
}

fn should_skip_note(note: &NoteEvent, notes: &[NoteEvent], index: usize, config: &HarmonyConfig) -> bool {
    if config.density_min_duration > 0 && note.duration < config.density_min_duration {
        return true;
    }
    if config.melisma_note_duration <= 0 || config.melisma_run_len <= 1 {
        return false;
    }
    if note.duration > config.melisma_note_duration {
        return false;
    }
    let breaks = |other: &NoteEvent, gap: i32| {
        other.part_id != note.part_id || other.duration > config.melisma_note_duration || gap > config.melisma_note_duration
    };
    let mut run_len = 1;
    let mut current = note;
    for previous in notes[..index].iter().rev() {
        if breaks(previous, current.abs_position - (previous.abs_position + previous.duration)) {
            break;
        }
        run_len += 1;
        current = previous;
    }
    current = note;
    for next in &notes[index + 1..] {
        if breaks(next, next.abs_position - (current.abs_position + current.duration)) {
            break;
        }
        run_len += 1;
        current = next;
    }
    run_len >= config.melisma_run_len
}

fn chord_for_position(chords: &[ChordWindow], position: i32) -> Option<&ChordWindow> {
    chords.iter().find(|c| c.start <= position && position < c.end).or(chords.last())
}

fn apply_velocity_humanize(note: &mut UNote, max_delta: i32, random: &mut DotNetRandom, project: &UProject) {
    let Some(descriptor) = project.expressions.get(abbr::VEL) else {
        return;
    };
    for exp in note.phoneme_expressions.iter_mut().filter(|e| e.abbr == abbr::VEL) {
        let delta = next_in(random, -max_delta, max_delta + 1);
        exp.value = (exp.value + delta as f32).clamp(descriptor.min, descriptor.max);
    }
}

/// `GenerateHarmonies`: one optional note per voice and melody note.
pub(crate) fn generate_harmonies(
    notes: &[NoteEvent],
    chords: &[ChordWindow],
    config: &HarmonyConfig,
    project: &UProject,
) -> Vec<Vec<Option<UNote>>> {
    let mut pitch_rng = DotNetRandom::new(config.seed);
    let mut timing_rng = DotNetRandom::new(config.seed ^ 0x4D3A2F11);
    let mut velocity_rng = DotNetRandom::new(config.seed ^ 0x17C9A5E3);
    let mut harmony_notes: Vec<Vec<Option<UNote>>> = vec![vec![None; notes.len()]; config.num_voices];
    let mut prev_pitches: Vec<Option<i32>> = vec![None; config.num_voices];
    let voice_order = choose_voice_order(&config.voice_ranges);
    let mut order_of = vec![0usize; config.num_voices];
    for (order, &voice) in voice_order.iter().enumerate() {
        order_of[voice] = order;
    }
    let mut previous_note: Option<&NoteEvent> = None;
    let mut stable_chord_tones: Option<Vec<i32>> = None;
    let style = config.style;

    for (idx, note) in notes.iter().enumerate() {
        if should_skip_note(note, notes, idx, config) {
            continue;
        }
        if let Some(previous) = previous_note {
            if previous.part_id != note.part_id
                || note.abs_position - (previous.abs_position + previous.duration) > config.ticks_per_beat * 2
            {
                prev_pitches.iter_mut().for_each(|p| *p = None);
            }
        }
        let chord_window = chord_for_position(chords, note.abs_position);
        let uncertain = chord_window.is_some_and(|c| c.low_confidence);
        let chord_tones: Vec<i32> = match chord_window {
            None => config.scale_pcs.clone(),
            Some(_) if uncertain => {
                stable_chord_tones.clone().unwrap_or_else(|| tonic_chord_pcs(config.key_index, config.mode))
            }
            Some(window) => window.chord.tones.clone(),
        };
        if let Some(window) = chord_window.filter(|_| !uncertain) {
            stable_chord_tones = Some(window.chord.tones.clone());
        }
        let mut candidate_pcs: Vec<i32> = Vec::new();
        for pc in chord_tones.iter().chain(&config.scale_pcs) {
            if !candidate_pcs.contains(pc) {
                candidate_pcs.push(*pc);
            }
        }
        let chord_strength = if uncertain { 0.35 } else { 1.0 };
        let beat_factor = strong_beat_factor(note.abs_position, config.ticks_per_beat, config.beats_per_bar, config.beat_unit);
        let dissonance_scale =
            style.dissonance_weight * if beat_factor >= 0.9 { config.strong_beat_weight } else { config.weak_beat_weight };

        let mut chosen: Vec<(usize, i32)> = Vec::new();
        for &voice in &voice_order {
            let range = config.voice_ranges[voice];
            let side = expected_side(range.0, range.1);
            let (min_pitch, max_pitch) =
                if config.ranges_relative { (note.tone + range.0, note.tone + range.1) } else { (range.0, range.1) };
            let mut candidates = build_candidates(&candidate_pcs, min_pitch, max_pitch);
            let mut crossing_enforced = false;
            let mut side_enforced = false;
            if config.avoid_crossing && !chosen.is_empty() {
                let lower_max = chosen.iter().map(|c| c.1).max().unwrap();
                let non_crossing: Vec<i32> = candidates.iter().copied().filter(|&c| c > lower_max).collect();
                if !non_crossing.is_empty() {
                    candidates = non_crossing;
                    crossing_enforced = true;
                }
            }
            if config.avoid_crossing && config.ranges_relative {
                let constrained: Vec<i32> = match side {
                    Some(Side::Below) => candidates.iter().copied().filter(|&c| c < note.tone).collect(),
                    Some(Side::Above) => candidates.iter().copied().filter(|&c| c > note.tone).collect(),
                    None => candidates.clone(),
                };
                if !constrained.is_empty() {
                    candidates = constrained;
                    side_enforced = true;
                }
            }

            let mut best_cost = f64::INFINITY;
            let mut best_pitch = note.tone;
            for &cand in &candidates {
                let mut cost = 0.0;
                if chord_tones.contains(&positive_mod(cand, 12)) {
                    cost += style.chord_bonus * chord_strength;
                } else {
                    cost += style.scale_penalty;
                }
                let interval = cand - note.tone;
                cost += interval_cost(interval, style);
                if let Some(prev) = prev_pitches[voice] {
                    let movement = (cand - prev).abs();
                    cost += movement as f64 * style.movement_weight;
                    if movement > 12 {
                        cost += style.wide_interval_penalty * (movement - 12) as f64;
                    }
                }
                if matches!(interval.abs() % 12, 1 | 2 | 6 | 11) {
                    cost += dissonance_scale;
                }
                if config.avoid_crossing {
                    if !crossing_enforced {
                        for &(other_voice, other_pitch) in &chosen {
                            if order_of[voice] > order_of[other_voice] && cand <= other_pitch {
                                cost += 4.0;
                            }
                            if order_of[voice] < order_of[other_voice] && cand >= other_pitch {
                                cost += 4.0;
                            }
                        }
                    }
                    if config.ranges_relative && !side_enforced {
                        if side == Some(Side::Below) && cand >= note.tone {
                            cost += 4.5;
                        }
                        if side == Some(Side::Above) && cand <= note.tone {
                            cost += 4.5;
                        }
                    }
                }
                if chosen.iter().any(|c| c.1 == cand) {
                    cost += 1.25;
                } else if chosen.iter().any(|c| positive_mod(c.1, 12) == positive_mod(cand, 12)) {
                    cost += 0.18;
                }
                if style.jitter > 0.0 {
                    cost += (next_double(&mut pitch_rng) * 2.0 - 1.0) * style.jitter;
                }
                if cost < best_cost {
                    best_cost = cost;
                    best_pitch = cand;
                }
            }
            chosen.push((voice, best_pitch));
        }

        for &(voice, pitch) in &chosen {
            let mut new_note = note.note.duplicate();
            new_note.tone = pitch;
            if config.blank_lyrics {
                new_note.lyric = String::new();
            } else if !config.lyric_replacement.trim().is_empty() {
                new_note.lyric = config.lyric_replacement.clone();
            }
            if config.humanize_timing > 0 {
                let offset = next_in(&mut timing_rng, -config.humanize_timing, config.humanize_timing + 1);
                let max_position = (note.part_duration - new_note.duration).max(0);
                new_note.position = (new_note.position + offset).clamp(0, max_position);
            }
            if config.humanize_velocity > 0 {
                apply_velocity_humanize(&mut new_note, config.humanize_velocity, &mut velocity_rng, project);
            }
            harmony_notes[voice][idx] = Some(new_note);
        }
        for voice in 0..config.num_voices {
            if let Some(h) = &harmony_notes[voice][idx] {
                prev_pitches[voice] = Some(h.tone);
            }
        }
        previous_note = Some(note);
    }
    harmony_notes
}

/// `GenerateSustainedHarmonies`: long pad notes per chord window, positions in project ticks.
pub(crate) fn generate_sustained_harmonies(
    target_notes: &[NoteEvent],
    chords: &[ChordWindow],
    config: &HarmonyConfig,
    lyric: &str,
) -> Vec<Vec<UNote>> {
    let mut result: Vec<Vec<UNote>> = vec![Vec::new(); config.num_voices];
    if target_notes.is_empty() || chords.is_empty() {
        return result;
    }
    let target_start = target_notes.iter().map(|n| n.abs_position).min().unwrap();
    let target_end = target_notes.iter().map(|n| n.abs_position + n.duration).max().unwrap();
    let mut tones: Vec<i32> = target_notes.iter().map(|n| n.tone).collect();
    tones.sort();
    let fallback_anchor = tones[target_notes.len() / 2];
    let pad_lyric = if config.blank_lyrics {
        String::new()
    } else if lyric.trim().is_empty() {
        "a".to_string()
    } else {
        lyric.trim().to_string()
    };
    let mut previous_pitches: Vec<Option<i32>> = vec![None; config.num_voices];
    let voice_order = choose_voice_order(&config.voice_ranges);
    let mut stable_chord_tones: Option<Vec<i32>> = None;

    for window in chords.iter().filter(|c| c.end > target_start && c.start < target_end) {
        let start = target_start.max(window.start);
        let end = target_end.min(window.end);
        if end - start < 10 {
            continue;
        }
        let anchor = fallback_anchor;
        let chord_tones = if window.low_confidence {
            stable_chord_tones.clone().unwrap_or_else(|| tonic_chord_pcs(config.key_index, config.mode))
        } else {
            window.chord.tones.clone()
        };
        if !window.low_confidence {
            stable_chord_tones = Some(window.chord.tones.clone());
        }
        let mut chosen: Vec<(usize, i32)> = Vec::new();
        for &voice in &voice_order {
            let range = config.voice_ranges[voice];
            let (min_pitch, max_pitch) =
                if config.ranges_relative { (anchor + range.0, anchor + range.1) } else { (range.0, range.1) };
            let mut candidates = build_candidates(&chord_tones, min_pitch, max_pitch);
            if config.avoid_crossing && !chosen.is_empty() {
                let lower_pitch = chosen.iter().map(|c| c.1).max().unwrap();
                let ordered: Vec<i32> = candidates.iter().copied().filter(|&c| c > lower_pitch).collect();
                if !ordered.is_empty() {
                    candidates = ordered;
                }
            }
            let center = (min_pitch + max_pitch) as f64 / 2.0;
            let mut best_cost = f64::INFINITY;
            let mut best_pitch = candidates[0];
            for &candidate in &candidates {
                let mut cost = (candidate as f64 - center).abs() * 0.08;
                if let Some(prev) = previous_pitches[voice] {
                    cost += (candidate - prev).abs() as f64 * config.style.movement_weight;
                }
                cost += interval_cost(candidate - anchor, config.style) * 0.35;
                if chosen.iter().any(|c| c.1 == candidate) {
                    cost += 8.0;
                }
                let pitch_class = positive_mod(candidate, 12);
                let duplicates = chosen.iter().filter(|c| positive_mod(c.1, 12) == pitch_class).count();
                cost += duplicates as f64 * 0.30;
                if cost < best_cost {
                    best_cost = cost;
                    best_pitch = candidate;
                }
            }
            chosen.push((voice, best_pitch));
        }
        for (voice, pitch) in chosen {
            match result[voice].last_mut() {
                Some(previous) if previous.end() == start && previous.tone == pitch => previous.duration += end - start,
                _ => {
                    let note = UNote {
                        position: start,
                        duration: end - start,
                        tone: pitch,
                        lyric: pad_lyric.clone(),
                        pitch: default_pitch(),
                        ..UNote::default()
                    };
                    result[voice].push(note);
                }
            }
            previous_pitches[voice] = Some(pitch);
        }
    }
    result
}

fn default_voice_ranges(style_name: &str, num_voices: usize, sustained_choir: bool) -> Vec<(i32, i32)> {
    if sustained_choir {
        let pool = [(-24, -13), (-19, -10), (-14, -7), (-9, -3), (3, 9), (7, 14), (10, 19), (15, 24)];
        if num_voices == 1 {
            return vec![pool[3]];
        }
        return (0..num_voices)
            .map(|i| pool[(i as f64 * (pool.len() as f64 - 1.0) / (num_voices as f64 - 1.0)).round_ties_even() as usize])
            .collect();
    }
    let presets: [(i32, i32); 4] = match style_name {
        "Cinematic" => [(-12, -5), (7, 14), (12, 19), (-19, -12)],
        "Choir" => [(-8, -3), (3, 8), (10, 16), (-16, -10)],
        "Randomized Human" => [(-8, -3), (3, 9), (10, 17), (-16, -10)],
        _ => [(-8, -3), (3, 8), (10, 16), (-16, -10)],
    };
    let mut result: Vec<(i32, i32)> = presets.iter().take(num_voices).copied().collect();
    let wider = [(-21, -14), (17, 23), (-26, -22), (24, 28)];
    let missing = num_voices.saturating_sub(result.len());
    result.extend(wider.iter().take(missing));
    result
}

/// The default ranges the dialog shows for a voice count.
pub fn harm_gen_default_ranges(style_name: &str, num_voices: usize, sustained_choir: bool) -> Vec<(i32, i32)> {
    default_voice_ranges(style_name, num_voices, sustained_choir)
}

fn normalize_ranges(ranges: &[(i32, i32)], num_voices: usize, sustained_choir: bool) -> Vec<(i32, i32)> {
    let fallback = default_voice_ranges("Choir", num_voices, sustained_choir);
    (0..num_voices).map(|i| ranges.get(i).or(fallback.get(i)).copied().unwrap_or((-8, 8))).collect()
}

fn harmony_labels(style_name: &str, num_voices: usize, sustained_choir: bool) -> Vec<String> {
    if sustained_choir {
        let labels = ["Bass 2", "Bass", "Tenor", "Alto", "Mezzo", "Soprano", "High Soprano", "Air"];
        return (0..num_voices).map(|i| labels.get(i).map_or_else(|| format!("Voice {}", i + 1), |l| l.to_string())).collect();
    }
    let labels: [&str; 4] = match style_name {
        "Cinematic" => ["Low Oct", "High Fifth", "High Oct", "Low Oct 2"],
        "Choir" => ["Alto", "Tenor", "Soprano", "Bass"],
        _ => ["Harmony 1", "Harmony 2", "Harmony 3", "Harmony 4"],
    };
    (0..num_voices).map(|i| labels.get(i).map_or_else(|| format!("Harmony {}", i + 1), |l| l.to_string())).collect()
}

fn voice_parts_of_track(project: &UProject, track_no: usize) -> Vec<&UVoicePart> {
    let mut parts: Vec<&UVoicePart> = project.parts.iter().filter_map(UPart::as_voice).filter(|p| p.track_no == track_no).collect();
    parts.sort_by_key(|p| p.position);
    parts
}

/// `GetNotesForTrack`: the track's notes ordered by absolute position, duration and index.
fn notes_for_track(project: &UProject, track_no: usize) -> Vec<NoteEvent> {
    let mut notes: Vec<NoteEvent> = Vec::new();
    for part in voice_parts_of_track(project, track_no) {
        for (note_index, note) in part.notes.iter().enumerate() {
            notes.push(NoteEvent {
                tone: note.tone,
                duration: note.duration,
                abs_position: part.position + note.position,
                part_id: part.id,
                part_duration: part.duration,
                note: note.clone(),
                note_index,
            });
        }
    }
    notes.sort_by_key(|n| (n.abs_position, n.duration, n.note_index));
    notes
}

/// UtauV's harmony generator: one new track per voice, its notes in new parts, all in one undo group.
pub struct HarmGenEdit {
    pub config: HarmGenConfig,
}

impl HarmGenEdit {
    pub fn new(config: HarmGenConfig) -> Self {
        HarmGenEdit { config }
    }

    fn harmony_track(&self, project: &UProject, base: &UTrack, label: &str) -> UTrack {
        let mut track = UTrack {
            track_no: project.tracks.len(),
            track_name: format!("{} - {}", base.track_name, label),
            track_color: base.track_color.clone(),
            singer: base.singer.clone(),
            singer_ref: base.singer_ref.clone(),
            renderer_settings: base.renderer_settings.clone(),
            volume: self.config.harmony_volume,
            phonemizer: base.phonemizer.clone(),
            phonemizer_id: base.phonemizer_id.clone(),
            phonemizer_tag: base.phonemizer_tag.clone(),
            ..UTrack::default()
        };
        let factory = self.config.phonemizer_full_name.as_deref().filter(|n| !n.trim().is_empty()).and_then(api::find_factory);
        if let Some(factory) = factory {
            track.phonemizer_id = factory.id;
            track.phonemizer_tag = factory.tag;
        }
        track
    }

    fn generate_for_track(
        &self,
        doc: &mut DocManager,
        track_index: usize,
        style: &'static StyleProfile,
        selected: Option<&HashSet<NoteId>>,
        selected_track_no: usize,
        detected_key: Option<(i32, KeyMode)>,
    ) {
        let config = &self.config;
        let project = doc.project();
        let all_notes = notes_for_track(project, track_index);
        if all_notes.is_empty() {
            return;
        }
        let mut notes = all_notes.clone();
        if let Some(selected) = selected.filter(|_| track_index == selected_track_no) {
            if !all_notes.iter().all(|n| selected.contains(&n.note.id)) {
                notes.retain(|n| selected.contains(&n.note.id));
                if notes.is_empty() {
                    return;
                }
            }
        }

        let ticks_per_beat = project.resolution();
        let (beats_per_bar, beat_unit) =
            project.time_signatures.first().map_or((4, 4), |ts| (ts.beat_per_bar, ts.beat_unit));
        let beat_ticks = (ticks_per_beat as f64 * (4.0 / beat_unit as f64)) as i32;
        let window_ticks = match config.window_size_index {
            0 => beat_ticks * beats_per_bar,
            1 => beat_ticks * 2,
            _ => beat_ticks,
        };
        let (key_index, mode) = if config.use_manual_key {
            (config.manual_key_index.clamp(0, 11), config.manual_mode)
        } else if let Some(key) = detected_key {
            key
        } else {
            detect_keys(all_notes.iter().map(|n| (n.tone, n.duration)), 1)
                .first()
                .map_or((0, KeyMode::Major), |k| (k.key_index, k.mode))
        };
        let chords = estimate_chords(
            &all_notes,
            key_index,
            mode,
            window_ticks,
            config.allow_sus,
            config.allow_sevenths,
            config.chord_confidence_threshold,
            config.use_manual_key,
            ticks_per_beat,
            beats_per_bar,
            beat_unit,
            config.strong_beat_weight,
            config.weak_beat_weight,
        );
        let voice_count = config.num_voices.clamp(1, 8) as usize;
        let gen_config = HarmonyConfig {
            num_voices: voice_count,
            style,
            key_index,
            mode,
            scale_pcs: scale_pcs(key_index, mode),
            ticks_per_beat,
            beats_per_bar,
            beat_unit,
            avoid_crossing: config.avoid_crossing,
            density_min_duration: config.density_min_duration,
            melisma_note_duration: config.melisma_note_duration,
            melisma_run_len: config.melisma_run_len,
            blank_lyrics: config.blank_lyrics,
            lyric_replacement: config.lyric_replacement.clone(),
            humanize_timing: config.humanize_timing,
            humanize_velocity: config.humanize_velocity,
            seed: config.seed,
            ranges_relative: config.ranges_relative,
            voice_ranges: if config.use_default_ranges {
                default_voice_ranges(style.name, voice_count, config.sustained_choir)
            } else {
                normalize_ranges(&config.voice_ranges, voice_count, config.sustained_choir)
            },
            strong_beat_weight: config.strong_beat_weight,
            weak_beat_weight: config.weak_beat_weight,
        };
        let labels = harmony_labels(style.name, voice_count, config.sustained_choir);
        let base = project.tracks[track_index].clone();

        if config.sustained_choir {
            let voices = generate_sustained_harmonies(&notes, &chords, &gen_config, &config.lyric_replacement);
            for (voice, source_notes) in voices.into_iter().enumerate() {
                let track = self.harmony_track(doc.project(), &base, &labels[voice]);
                let (track_no, track_name) = (track.track_no, track.track_name.clone());
                doc.execute(Box::new(AddTrackCommand::new(track)));
                let Some(part_position) = source_notes.iter().map(|n| n.position).min() else {
                    continue;
                };
                let mut part = UVoicePart { name: format!("{track_name} Part"), track_no, position: part_position, ..Default::default() };
                for mut note in source_notes {
                    note.position -= part_position;
                    part.insert_note(note);
                }
                part.duration = part.notes.iter().map(|n| n.end()).max().unwrap_or(0).max(10);
                doc.execute(Box::new(AddPartCommand::new(UPart::Voice(part))));
            }
        } else {
            let harmony = generate_harmonies(&notes, &chords, &gen_config, project);
            let voice_parts: Vec<(PartId, i32, i32)> =
                voice_parts_of_track(project, track_index).iter().map(|p| (p.id, p.position, p.duration)).collect();
            for (voice, voice_notes) in harmony.into_iter().enumerate() {
                let track = self.harmony_track(doc.project(), &base, &labels[voice]);
                let (track_no, track_name) = (track.track_no, track.track_name.clone());
                doc.execute(Box::new(AddTrackCommand::new(track)));
                for &(part_id, position, duration) in &voice_parts {
                    let mut part = UVoicePart { name: format!("{track_name} Part"), track_no, position, ..Default::default() };
                    for (event, note) in notes.iter().zip(&voice_notes) {
                        if let Some(note) = note.as_ref().filter(|_| event.part_id == part_id) {
                            part.insert_note(note.clone());
                        }
                    }
                    if part.notes.is_empty() {
                        continue;
                    }
                    part.duration = duration.max(part.notes.iter().map(|n| n.end()).max().unwrap());
                    doc.execute(Box::new(AddPartCommand::new(UPart::Voice(part))));
                }
            }
        }
    }
}

impl BatchEdit for HarmGenEdit {
    fn name(&self) -> &str {
        "pianoroll.menu.notes.harmgen"
    }

    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        if self.config.track_indexes.is_empty() {
            return;
        }
        let Some(part) = part_of(doc, part_id) else {
            return;
        };
        let selected_track_no = part.track_no;
        let style = style_profile(&self.config.style_name).unwrap_or(&STYLE_PROFILES[0]);
        let selected: Option<HashSet<NoteId>> = (!selected_notes.is_empty()).then(|| selected_notes.iter().copied().collect());

        doc.start_undo_group(Some(self.name()), true);
        let detected_key = if self.config.use_manual_key {
            None
        } else {
            let project = doc.project();
            let notes = project
                .parts
                .iter()
                .filter_map(UPart::as_voice)
                .filter(|p| self.config.track_indexes.contains(&(p.track_no as i32)))
                .flat_map(|p| p.notes.iter().map(|n| (n.tone, n.duration)));
            detect_keys(notes, 1).first().map(|k| (k.key_index, k.mode))
        };
        let mut seen = HashSet::new();
        for &track_index in &self.config.track_indexes {
            if !seen.insert(track_index) || track_index < 0 || track_index as usize >= doc.project().tracks.len() {
                continue;
            }
            self.generate_for_track(doc, track_index as usize, style, selected.as_ref(), selected_track_no, detected_key);
        }
        doc.end_undo_group();
    }
}

#[cfg(test)]
mod tests {
    use openutau_core::format::ustx;

    use super::*;

    fn event(tone: i32, position: i32) -> NoteEvent {
        let note = UNote { tone, position, duration: 480, ..UNote::default() };
        NoteEvent { tone, duration: 480, abs_position: position, part_id: 0, part_duration: 0, note, note_index: 0 }
    }

    fn chords(notes: &[NoteEvent], key_index: i32, mode: KeyMode) -> Vec<ChordWindow> {
        estimate_chords(notes, key_index, mode, 480, true, true, 0.45, true, 480, 4, 4, 1.0, 0.5)
    }

    #[test]
    fn detect_keys_prefers_c_major_for_a_diatonic_phrase() {
        let notes = [(60, 960), (64, 480), (67, 960), (62, 480), (65, 480), (69, 480), (71, 480), (60, 960)];
        let result = detect_keys(notes, 1);
        assert_eq!(result.len(), 1);
        assert_eq!((result[0].key_index, result[0].mode), (0, KeyMode::Major));
        assert!((0.0..=1.0).contains(&result[0].confidence));
    }

    #[test]
    fn chord_sequence_uses_context_instead_of_root_enumeration_order() {
        let notes = [event(60, 0), event(64, 0), event(67, 0), event(67, 480), event(71, 480), event(74, 480)];
        let windows = chords(&notes, 0, KeyMode::Major);
        assert_eq!(windows.len(), 2);
        assert_eq!((windows[0].chord.root, windows[0].chord.quality), (0, "maj"));
        assert_eq!((windows[1].chord.root, windows[1].chord.quality), (7, "maj"));
    }

    #[test]
    fn compound_preferred_intervals_are_not_reduced_to_unison() {
        let style = style_profile("Cinematic").unwrap();
        assert_eq!(interval_cost(12, style), 0.0);
        assert_eq!(interval_cost(19, style), 0.0);
    }

    #[test]
    fn manual_minor_allows_major_dominant() {
        let notes = [event(64, 0), event(68, 0), event(71, 0)];
        let windows = chords(&notes, 9, KeyMode::Minor);
        assert_eq!(windows.len(), 1);
        assert_eq!((windows[0].chord.root, windows[0].chord.quality), (4, "maj"));
    }

    #[test]
    fn single_melody_note_has_low_chord_confidence() {
        let windows = chords(&[event(64, 0)], 0, KeyMode::Major);
        assert_eq!(windows.len(), 1);
        assert!(windows[0].low_confidence);
        assert!((0.0..=0.45).contains(&windows[0].confidence));
    }

    #[test]
    fn sustained_choir_creates_long_lyric_a_pad_notes() {
        let target = [event(60, 0), event(64, 480)];
        let chord = ChordInfo { root: 0, quality: "maj", tones: vec![0, 4, 7] };
        let windows = [
            ChordWindow { start: 0, end: 480, chord: chord.clone(), confidence: 1.0, low_confidence: false },
            ChordWindow { start: 480, end: 960, chord, confidence: 1.0, low_confidence: false },
        ];
        let config = HarmonyConfig {
            num_voices: 4,
            style: style_profile("Choir").unwrap(),
            key_index: 0,
            mode: KeyMode::Major,
            scale_pcs: vec![0, 2, 4, 5, 7, 9, 11],
            ticks_per_beat: 480,
            beats_per_bar: 4,
            beat_unit: 4,
            avoid_crossing: true,
            density_min_duration: 0,
            melisma_note_duration: 0,
            melisma_run_len: 4,
            blank_lyrics: false,
            lyric_replacement: String::new(),
            humanize_timing: 0,
            humanize_velocity: 0,
            seed: 0,
            ranges_relative: true,
            voice_ranges: vec![(-19, -10), (-9, -3), (3, 9), (10, 19)],
            strong_beat_weight: 1.0,
            weak_beat_weight: 0.5,
        };
        let result = generate_sustained_harmonies(&target, &windows, &config, "");
        assert_eq!(result.len(), 4);
        for voice in &result {
            assert_eq!(voice.len(), 1);
            assert_eq!(voice[0].duration, 960);
            assert_eq!(voice[0].lyric, "a");
        }
    }

    #[test]
    fn default_ranges_spread_the_choir_pool_and_widen_past_four_voices() {
        assert_eq!(default_voice_ranges("Pop", 1, true), [(-9, -3)]);
        assert_eq!(default_voice_ranges("Pop", 3, true), [(-24, -13), (3, 9), (15, 24)]);
        assert_eq!(default_voice_ranges("Pop", 6, false).last(), Some(&(17, 23)));
        assert_eq!(harmony_labels("Pop", 5, false)[4], "Harmony 5");
    }

    fn lead_doc() -> (DocManager, PartId) {
        let mut project = ustx::create();
        project.tracks[0].track_name = "Lead".into();
        let mut part = UVoicePart { track_no: 0, position: 0, duration: 8 * 480, ..Default::default() };
        for (i, tone) in [60, 64, 67, 62, 65, 69, 71, 72].into_iter().enumerate() {
            part.insert_note(UNote { position: i as i32 * 480, duration: 480, tone, lyric: "a".into(), ..UNote::default() });
        }
        let id = part.id;
        project.parts.push(UPart::Voice(part));
        let mut doc = DocManager::new();
        doc.load_project(project);
        (doc, id)
    }

    fn manual_c_major(num_voices: i32) -> HarmGenConfig {
        HarmGenConfig { track_indexes: vec![0], num_voices, use_manual_key: true, ..HarmGenConfig::default() }
    }

    fn harmony_part(doc: &DocManager, track_no: usize) -> &UVoicePart {
        doc.project().parts.iter().filter_map(UPart::as_voice).find(|p| p.track_no == track_no).unwrap()
    }

    #[test]
    fn run_adds_one_track_per_voice_with_notes_on_the_scale_and_undoes_at_once() {
        let (mut doc, part_id) = lead_doc();
        HarmGenEdit::new(manual_c_major(2)).run(&mut doc, part_id, &[]);

        let project = doc.project();
        assert_eq!(project.tracks.len(), 3);
        for voice in 0..2 {
            let track = &project.tracks[voice + 1];
            assert!(track.track_name.ends_with(&format!("Harmony {}", voice + 1)));
            assert_eq!(track.track_no, voice + 1);
            let part = harmony_part(&doc, voice + 1);
            assert!(!part.notes.is_empty());
            for note in &part.notes {
                assert!([0, 2, 4, 5, 7, 9, 11].contains(&note.tone.rem_euclid(12)));
                assert!((60 - 24..=72 + 24).contains(&note.tone));
            }
        }
        assert_eq!(project.tracks[1].volume, -5.0);

        doc.undo();
        assert_eq!(doc.project().tracks.len(), 1);
        assert_eq!(doc.project().parts.len(), 1);
    }

    #[test]
    fn run_honours_the_selection_instead_of_the_whole_part() {
        let (mut doc, part_id) = lead_doc();
        let second = harmony_part(&doc, 0).notes[1].id;
        HarmGenEdit::new(manual_c_major(1)).run(&mut doc, part_id, &[second]);
        assert_eq!(harmony_part(&doc, 1).notes.len(), 1);
    }

    #[test]
    fn run_ignores_track_indexes_outside_the_project() {
        let (mut doc, part_id) = lead_doc();
        let config = HarmGenConfig { track_indexes: vec![5], ..manual_c_major(2) };
        HarmGenEdit::new(config).run(&mut doc, part_id, &[]);
        assert_eq!(doc.project().tracks.len(), 1);
        assert!(!doc.undo_state().0);
    }

    #[test]
    fn run_generates_eight_voices_when_asked() {
        let (mut doc, part_id) = lead_doc();
        HarmGenEdit::new(manual_c_major(8)).run(&mut doc, part_id, &[]);
        let names: Vec<&str> = doc.project().tracks[1..].iter().map(|t| t.track_name.as_str()).collect();
        assert_eq!(names.len(), 8);
        assert_eq!(names.iter().collect::<HashSet<_>>().len(), 8);
        assert!(names.iter().all(|n| n.starts_with("Lead - ")));
    }

    #[test]
    fn sustained_choir_run_puts_pads_in_parts_at_the_target_start() {
        let (mut doc, part_id) = lead_doc();
        let config = HarmGenConfig { sustained_choir: true, ..manual_c_major(4) };
        HarmGenEdit::new(config).run(&mut doc, part_id, &[]);
        assert_eq!(doc.project().tracks.len(), 5);
        assert!(doc.project().tracks[1].track_name.ends_with("Bass 2"));
        let part = harmony_part(&doc, 1);
        assert_eq!(part.position, 0);
        assert!(part.notes.iter().all(|n| n.lyric == "a"));
        assert_eq!(part.duration, part.notes.iter().map(|n| n.end()).max().unwrap());
    }
}
