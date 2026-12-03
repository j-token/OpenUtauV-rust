//! `CoeiroinkPhonemizer` and `CoeiroinkPlusPhonemizer`: one phoneme per mora, the Plus variant
//! splitting each consonant ahead of its vowel.

use openutau_core::api::{Note, Phoneme, Phonemizer, PhonemizerContext, PhonemizerResult};
use openutau_core::ustx::SingerRef;
use openutau_core::util::TimeAxis;

use crate::kana::{self, PAUSE_PHONEME};

fn lyric(note: &Note) -> &str {
    note.phonetic_hint.as_deref().filter(|h| !h.is_empty()).unwrap_or(&note.lyric)
}

/// The phonemes of each note; `split` writes a mora's phonemes, or `None` to write it whole.
fn process(notes: &[Note], mut split: impl FnMut(&kana::CoeiroinkMora, usize, i32, i32) -> Option<Vec<Phoneme>>) -> anyhow::Result<PhonemizerResult> {
    let mut phonemes = Vec::new();
    for note in notes {
        let lyric = lyric(note);
        if lyric.trim().is_empty() || kana::is_extension(lyric) {
            continue;
        }
        let offset = note.position - notes[0].position;
        if kana::is_rest(lyric) {
            phonemes.push(Phoneme::new(PAUSE_PHONEME, offset));
            continue;
        }
        let Some(moras) = kana::try_parse(lyric) else {
            anyhow::bail!("Unrecognized lyric \"{lyric}\"");
        };
        let count = moras.len() as i32;
        for (i, mora) in moras.iter().enumerate() {
            let position = offset + note.duration * i as i32 / count;
            match split(mora, moras.len(), position, note.duration / count) {
                Some(split) => phonemes.extend(split),
                None => phonemes.push(Phoneme::new(if moras.len() == 1 { lyric.trim().to_string() } else { mora.to_string() }, position)),
            }
        }
    }
    Ok(PhonemizerResult { phonemes })
}

#[derive(Default)]
pub struct CoeiroinkPhonemizer;

impl Phonemizer for CoeiroinkPhonemizer {
    fn set_singer(&mut self, _singer: Option<SingerRef>) -> anyhow::Result<()> {
        Ok(())
    }

    fn process(
        &mut self,
        notes: &[Note],
        _prev: Option<&Note>,
        _next: Option<&Note>,
        _prev_neighbour: Option<&Note>,
        _next_neighbour: Option<&Note>,
        _prevs: &[Note],
        _ctx: &PhonemizerContext,
    ) -> anyhow::Result<PhonemizerResult> {
        process(notes, |_, _, _, _| None)
    }
}

/// `ConsonantTicks`: the default consonant length at the mora's tempo, within half the mora.
pub fn consonant_ticks(time_axis: &TimeAxis, consonant: &str, tick_position: i32, mora_duration: i32) -> i32 {
    let start_ms = time_axis.tick_pos_to_ms_pos(tick_position as f64);
    let ticks = time_axis.ms_pos_to_tick_pos(start_ms + kana::default_consonant_ms(consonant)) - tick_position;
    ticks.clamp(1, 1.max(mora_duration / 2))
}

#[derive(Default)]
pub struct CoeiroinkPlusPhonemizer;

impl Phonemizer for CoeiroinkPlusPhonemizer {
    fn set_singer(&mut self, _singer: Option<SingerRef>) -> anyhow::Result<()> {
        Ok(())
    }

    fn process(
        &mut self,
        notes: &[Note],
        _prev: Option<&Note>,
        _next: Option<&Note>,
        _prev_neighbour: Option<&Note>,
        _next_neighbour: Option<&Note>,
        _prevs: &[Note],
        ctx: &PhonemizerContext,
    ) -> anyhow::Result<PhonemizerResult> {
        let start = notes[0].position;
        process(notes, |mora, _, position, mora_duration| {
            let consonant = mora.consonant.as_ref().filter(|_| !mora.is_geminate())?;
            let lead = consonant_ticks(&ctx.time_axis, consonant, start + position, mora_duration);
            Some(vec![Phoneme::new(format!("{consonant}{}", mora.vowel), position), Phoneme::new(mora.vowel.clone(), position + lead)])
        })
    }
}

#[cfg(test)]
mod tests {
    use openutau_core::ustx::{UTempo, UTimeSignature};

    use super::*;

    fn ctx() -> PhonemizerContext {
        let mut ctx = PhonemizerContext::default();
        ctx.time_axis.build_segments(480, &[UTimeSignature::new(0, 4, 4)], &[UTempo::new(0, 120.0)]);
        ctx
    }

    fn note(lyric: &str, position: i32, duration: i32) -> Note {
        Note { lyric: lyric.into(), tone: 60, position, duration, ..Default::default() }
    }

    fn run(phonemizer: &mut dyn Phonemizer, notes: &[Note]) -> anyhow::Result<Vec<(String, i32)>> {
        let result = phonemizer.process(notes, None, None, None, None, &[], &ctx())?;
        Ok(result.phonemes.into_iter().map(|p| (p.phoneme, p.position)).collect())
    }

    #[test]
    fn moras_split_the_note_evenly() {
        let notes = vec![note("かっ", 480, 480), note("ー", 960, 240), note("R", 1200, 240), note(" か ", 1440, 240)];

        let phonemes = run(&mut CoeiroinkPhonemizer, &notes).unwrap();

        assert_eq!(phonemes, vec![("k a".into(), 0), ("cl".into(), 240), ("pau".into(), 720), ("か".into(), 960)]);
        assert_eq!(run(&mut CoeiroinkPhonemizer, &[note("xyz", 0, 480)]).unwrap_err().to_string(), "Unrecognized lyric \"xyz\"");
    }

    #[test]
    fn plus_puts_consonants_before_vowels() {
        let hinted = Note { phonetic_hint: Some("ch a".into()), ..note("x", 0, 480) };

        assert_eq!(run(&mut CoeiroinkPlusPhonemizer, &[note("か", 0, 480)]).unwrap(), vec![("ka".into(), 0), ("a".into(), 48)]);
        assert_eq!(run(&mut CoeiroinkPlusPhonemizer, &[hinted]).unwrap(), vec![("cha".into(), 0), ("a".into(), 96)]);
        assert_eq!(run(&mut CoeiroinkPlusPhonemizer, &[note("あっ", 0, 480)]).unwrap(), vec![("a".into(), 0), ("cl".into(), 240)]);
        assert_eq!(consonant_ticks(&ctx().time_axis, "ch", 0, 60), 30);
    }
}
