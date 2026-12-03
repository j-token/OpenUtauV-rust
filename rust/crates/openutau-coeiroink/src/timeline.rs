//! C# `CoeiroinkTimeline`: the model's token sequence for the sung syllables, with accent
//! markers, and the frames each token gets so the vowels land on the notes.

use std::collections::HashSet;

use crate::kana::{CoeiroinkMora, GEMINATE};

pub const START_TOKEN: &str = "^";
pub const END_TOKEN: &str = "$";
pub const PAUSE_TOKEN: &str = "_";
pub const BOUNDARY_TOKEN: &str = "#";
pub const FALL_TOKEN: &str = "]";

pub const PAUSE_THRESHOLD_MS: f64 = 50.0;
pub const MAX_PHRASE_MORAS: usize = 8;
pub const MAX_CONSONANT_FRAMES: i32 = 14;
pub const MAX_MARKER_FRAMES: i32 = 3;
pub const TAIL_FRAMES: i32 = 9;
pub const MAX_VOWEL_FRAMES: i32 = 10;
pub const MAX_GEMINATE_FRAMES: i32 = 6;
pub const START_MODEL_FRAMES: i32 = 2;
pub const MAX_PAUSE_MODEL_FRAMES: i32 = 8;

pub const CARRIER_TOKENS: [&str; 8] = ["a", "r", "i", "g", "a", "t", "o", "u"];

#[derive(Clone, Debug, PartialEq)]
pub struct CoeiroinkSyllable {
    pub mora: CoeiroinkMora,
    pub start_ms: f64,
    pub end_ms: f64,
    pub tone: i32,
    pub consonant_ms: Option<f64>,
    pub pause_before: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenRole {
    Start,
    Boundary,
    Pause,
    Consonant,
    Vowel,
    Marker,
    Tail,
    Carrier,
    End,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TokenPlan {
    pub tokens: Vec<String>,
    pub roles: Vec<TokenRole>,
    /// The syllable of each token: -1 for the start, the syllable count after the last.
    pub mora_indexes: Vec<i32>,
    pub phrase_token_count: usize,
}

impl TokenPlan {
    fn add(&mut self, token: &str, role: TokenRole, mora: i32) {
        self.tokens.push(token.to_string());
        self.roles.push(role);
        self.mora_indexes.push(mora);
    }
}

fn is_pause(syllables: &[CoeiroinkSyllable], k: usize) -> bool {
    syllables[k].pause_before || syllables[k].start_ms - syllables[k - 1].end_ms >= PAUSE_THRESHOLD_MS
}

struct Markers {
    phrase_starts: HashSet<usize>,
    after: Vec<Vec<&'static str>>,
}

fn build_markers(syllables: &[CoeiroinkSyllable]) -> Markers {
    let mut markers = Markers { phrase_starts: HashSet::new(), after: vec![Vec::new(); syllables.len()] };
    let mut start = 0;
    for k in 1..=syllables.len() {
        let end = k == syllables.len();
        let pause = !end && is_pause(syllables, k);
        let forced = !end && k - start >= MAX_PHRASE_MORAS;
        if end || pause || forced {
            add_accent(syllables, start, k, &mut markers);
            if !end {
                markers.phrase_starts.insert(k);
            }
            start = k;
        }
    }
    markers
}

/// A fall after the last mora near the highest pitch of an accent phrase.
fn add_accent(syllables: &[CoeiroinkSyllable], start: usize, end: usize, markers: &mut Markers) {
    let count = end - start;
    if count < 2 {
        return;
    }
    let tones: Vec<i32> = syllables[start..end].iter().map(|s| s.tone).collect();
    let max = *tones.iter().max().expect("two or more tones");
    let min = *tones.iter().min().expect("two or more tones");
    if max == min {
        return;
    }
    let high = tones.iter().position(|&t| t == max).expect("the maximum");
    let mut nucleus = high;
    while nucleus + 1 < count && tones[nucleus + 1] >= max - 1 {
        nucleus += 1;
    }
    if nucleus < count - 1 {
        markers.after[start + nucleus].push(FALL_TOKEN);
    }
}

/// `BuildPlan`: `^`, the syllables with pauses, boundaries and accent falls, and `$`; a carrier
/// phrase after a pause when `carrier` is set.
pub fn build_plan(syllables: &[CoeiroinkSyllable], carrier: bool) -> TokenPlan {
    let mut plan = TokenPlan::default();
    plan.add(START_TOKEN, TokenRole::Start, -1);
    let markers = build_markers(syllables);
    for (k, syllable) in syllables.iter().enumerate() {
        let index = k as i32;
        if k > 0 {
            if is_pause(syllables, k) {
                plan.add(PAUSE_TOKEN, TokenRole::Pause, index);
            } else if markers.phrase_starts.contains(&k) {
                plan.add(BOUNDARY_TOKEN, TokenRole::Boundary, index);
            }
        }
        if let Some(consonant) = &syllable.mora.consonant {
            plan.add(consonant, TokenRole::Consonant, index);
        }
        plan.add(&syllable.mora.vowel, TokenRole::Vowel, index);
        for marker in &markers.after[k] {
            plan.add(marker, TokenRole::Marker, index);
        }
    }
    let count = syllables.len() as i32;
    if carrier {
        plan.add(PAUSE_TOKEN, TokenRole::Tail, count);
        plan.phrase_token_count = plan.tokens.len();
        for token in CARRIER_TOKENS {
            plan.add(token, TokenRole::Carrier, count);
        }
        plan.add(END_TOKEN, TokenRole::End, count);
    } else {
        plan.add(END_TOKEN, TokenRole::End, count);
        plan.phrase_token_count = plan.tokens.len();
    }
    plan
}

/// `ModelFrames`: the duration model's frames, capped where it tends to run long.
pub fn model_frames(plan: &TokenPlan, output: &[i32]) -> Vec<i32> {
    output
        .iter()
        .enumerate()
        .map(|(i, &frames)| match plan.roles[i] {
            TokenRole::Start => frames.min(START_MODEL_FRAMES),
            TokenRole::Pause => frames.min(MAX_PAUSE_MODEL_FRAMES),
            TokenRole::Vowel => frames.min(if plan.tokens[i] == GEMINATE { MAX_GEMINATE_FRAMES } else { MAX_VOWEL_FRAMES }),
            _ => frames,
        })
        .collect()
}

/// `SustainMask`: the sung vowels.
pub fn sustain_mask(plan: &TokenPlan) -> Vec<bool> {
    plan.tokens.iter().zip(&plan.roles).map(|(token, role)| *role == TokenRole::Vowel && token != GEMINATE).collect()
}

fn round(value: f64) -> i32 {
    value.round_ties_even() as i32
}

/// `Allocate`: frames per token, so each vowel starts at its note and lasts to the next mora.
pub fn allocate(plan: &TokenPlan, syllables: &[CoeiroinkSyllable], predicted: &[f32], start_ms: f64, frame_ms: f64) -> Vec<i32> {
    let count = syllables.len();
    let mut anchors = vec![0i32; count];
    let mut ends = vec![0i32; count];
    for k in 0..count {
        let min_anchor = if k == 0 { 2 } else { anchors[k - 1] + 3 };
        anchors[k] = min_anchor.max(round((syllables[k].start_ms - start_ms) / frame_ms));
        ends[k] = (anchors[k] + 2).max(round((syllables[k].end_ms - start_ms) / frame_ms));
    }

    let mut consonant = vec![0i32; count];
    let mut boundary = vec![0i32; count];
    let mut marker_frames = vec![0i32; count];
    let mut pause = vec![false; count];
    for i in 0..plan.tokens.len() {
        let k = plan.mora_indexes[i];
        let mut frames = 1.max(predicted[i].ceil() as i32);
        match plan.roles[i] {
            TokenRole::Consonant => {
                let k = k as usize;
                let available = if k == 0 { anchors[0] - 1 } else { (anchors[k] - anchors[k - 1]) / 2 };
                if let Some(ms) = syllables[k].consonant_ms {
                    frames = 1.max(round(ms / frame_ms));
                }
                consonant[k] = frames.clamp(1, 1.max(MAX_CONSONANT_FRAMES.min(available)));
            }
            TokenRole::Boundary => boundary[k as usize] = frames.min(MAX_MARKER_FRAMES),
            TokenRole::Pause => pause[k as usize] = true,
            TokenRole::Marker => marker_frames[k as usize] += frames.min(MAX_MARKER_FRAMES),
            _ => {}
        }
    }

    let pre_start = |k: usize| anchors[k] - consonant[k] - boundary[k];
    let vowel_end = |k: usize| {
        if k == count - 1 {
            return ends[k];
        }
        let limit = pre_start(k + 1);
        if pause[k + 1] {
            return ends[k].min(limit - 1);
        }
        limit
    };

    let carrier_plan = plan.roles.contains(&TokenRole::Tail);
    (0..plan.tokens.len())
        .map(|i| {
            let k = plan.mora_indexes[i];
            let predicted_frames = 1.max(predicted[i].ceil() as i32);
            match plan.roles[i] {
                TokenRole::Start => 1.max(pre_start(0)),
                TokenRole::Boundary => boundary[k as usize],
                TokenRole::Pause => 1.max(pre_start(k as usize) - vowel_end(k as usize - 1)),
                TokenRole::Consonant => consonant[k as usize],
                TokenRole::Vowel => 1.max(vowel_end(k as usize) - anchors[k as usize] - marker_frames[k as usize]),
                TokenRole::Marker => 1.max(MAX_MARKER_FRAMES.min(predicted[i].ceil() as i32)),
                TokenRole::End => {
                    if carrier_plan {
                        predicted_frames
                    } else {
                        TAIL_FRAMES
                    }
                }
                TokenRole::Tail => TAIL_FRAMES,
                TokenRole::Carrier => predicted_frames,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syllable(consonant: Option<&str>, vowel: &str, start_ms: f64, end_ms: f64, tone: i32) -> CoeiroinkSyllable {
        CoeiroinkSyllable { mora: CoeiroinkMora::new(consonant, vowel), start_ms, end_ms, tone, consonant_ms: None, pause_before: false }
    }

    #[test]
    fn plans_mark_pauses_boundaries_and_accent_falls() {
        let syllables = vec![
            syllable(Some("k"), "a", 0.0, 500.0, 60),
            syllable(None, "i", 500.0, 1000.0, 62),
            syllable(Some("t"), "o", 1000.0, 1500.0, 59),
            syllable(None, "a", 1600.0, 2000.0, 60),
        ];

        let plan = build_plan(&syllables, false);

        assert_eq!(plan.tokens, vec!["^", "k", "a", "i", "]", "t", "o", "_", "a", "$"]);
        assert_eq!(plan.mora_indexes, vec![-1, 0, 0, 1, 1, 2, 2, 3, 3, 4]);
        assert_eq!(plan.phrase_token_count, 10);
        let carrier = build_plan(&syllables, true);
        assert_eq!(&carrier.tokens[9..], &["_", "a", "r", "i", "g", "a", "t", "o", "u", "$"]);
        assert_eq!(carrier.phrase_token_count, 10);
    }

    #[test]
    fn long_phrases_split_at_eight_moras() {
        let syllables: Vec<_> = (0..9).map(|i| syllable(None, "a", i as f64 * 100.0, (i + 1) as f64 * 100.0, 60)).collect();

        let plan = build_plan(&syllables, false);

        assert_eq!(plan.tokens.iter().filter(|t| *t == BOUNDARY_TOKEN).count(), 1);
        assert_eq!(plan.tokens[9], BOUNDARY_TOKEN);
    }

    #[test]
    fn model_frames_cap_and_sustain_vowels() {
        let syllables = vec![syllable(None, "cl", 0.0, 100.0, 60), syllable(None, "a", 200.0, 400.0, 60)];
        let plan = build_plan(&syllables, false);

        assert_eq!(plan.tokens, vec!["^", "cl", "_", "a", "$"]);
        assert_eq!(model_frames(&plan, &[5, 9, 20, 30, 7]), vec![2, 6, 8, 10, 7]);
        assert_eq!(sustain_mask(&plan), vec![false, false, false, true, false]);
    }

    #[test]
    fn vowels_start_at_their_notes() {
        let syllables = vec![syllable(Some("k"), "a", 100.0, 300.0, 60), syllable(Some("s"), "a", 300.0, 500.0, 60)];
        let plan = build_plan(&syllables, false);

        let frames = allocate(&plan, &syllables, &[1.0, 3.2, 5.0, 2.0, 5.0, 1.0], 0.0, 10.0);

        assert_eq!(plan.tokens, vec!["^", "k", "a", "s", "a", "$"]);
        assert_eq!(frames, vec![6, 4, 18, 2, 20, 9]);
        assert_eq!(frames[..2].iter().sum::<i32>(), 10);
        assert_eq!(frames[..4].iter().sum::<i32>(), 30);
    }
}
