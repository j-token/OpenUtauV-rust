//! The label writing of C# `HTSLabelRenderer`: a phrase padded by one bar of pau at each end,
//! written as a full-context score and a mono timing label from the phonemes OpenUtau placed.

use std::fmt;
use std::path::Path;

use openutau_core::util::TimeAxis;
use openutau_phonemizers::g2p::G2p;
use openutau_render::RenderPhrase;

use crate::context::{note_to_phonemes, HtsNote, HtsPhoneme, HtsSentence};
use crate::dictionary::HtsDictionary;
use crate::util::round;

pub struct HtsRenderNote {
    pub lyric: String,
    pub tone: i32,
    /// Ticks from the phrase position.
    pub position: i32,
    pub duration: i32,
    /// Index of the note in the part.
    pub note_index: usize,
}

pub struct HtsRenderPhone {
    pub phoneme: String,
    pub position_ms: f64,
    pub end_ms: f64,
    pub note_index: Option<usize>,
}

/// What the label writer reads of a `RenderPhrase`.
pub struct HtsRenderPhrase<'a> {
    pub time_axis: &'a TimeAxis,
    pub position: i32,
    pub duration: i32,
    pub position_ms: f64,
    pub end_ms: f64,
    pub notes: Vec<HtsRenderNote>,
    pub phones: Vec<HtsRenderPhone>,
}

impl<'a> HtsRenderPhrase<'a> {
    pub fn from_phrase(phrase: &'a RenderPhrase) -> Self {
        HtsRenderPhrase {
            time_axis: &phrase.time_axis,
            position: phrase.position,
            duration: phrase.duration,
            position_ms: phrase.position_ms,
            end_ms: phrase.end_ms,
            notes: phrase
                .notes
                .iter()
                .map(|n| HtsRenderNote { lyric: n.lyric.clone(), tone: n.tone, position: n.position, duration: n.duration, note_index: n.note_index })
                .collect(),
            phones: phrase
                .phones
                .iter()
                .map(|p| HtsRenderPhone { phoneme: p.phoneme.clone(), position_ms: p.position_ms, end_ms: p.end_ms, note_index: p.note_index })
                .collect(),
        }
    }
}

/// One bar at the tempo and time signature of `tick`, in whole ms.
pub fn bar_length_ms(time_axis: &TimeAxis, tick: i32) -> i32 {
    let sig = time_axis.time_signature_at_tick(tick);
    round(60000.0 / time_axis.get_bpm_at_tick(tick) * sig.beat_per_bar as f64) as i32
}

/// The silence `Layout` puts before and after a phrase: a bar each.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HtsPadding {
    pub head_ms: f64,
    pub tail_ms: f64,
}

impl HtsPadding {
    pub fn of(time_axis: &TimeAxis, position: i32, duration: i32) -> Self {
        HtsPadding { head_ms: bar_length_ms(time_axis, position) as f64, tail_ms: bar_length_ms(time_axis, position + duration) as f64 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonoLabel {
    pub symbol: String,
    pub start_ms: f64,
    pub end_ms: f64,
}

impl fmt::Display for MonoLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", round(self.start_ms * 10000.0) as i64, round(self.end_ms * 10000.0) as i64, self.symbol)
    }
}

/// The overridable parts of `HTSLabelRenderer`.
pub trait HtsRenderHooks {
    /// `CustomHTSNoteContext`: sung notes say whether their lyric is a macron entry.
    fn note_context(&self, note: &mut HtsNote, render_note: &HtsRenderNote, dictionary: &HtsDictionary) {
        if !note.is_rest && !note.is_slur {
            note.lang_dependent = if dictionary.macron_lyrics.contains(&render_note.lyric) { "1" } else { "0" }.into();
        }
    }

    fn phoneme_context(&self, _phonemes: &mut [HtsPhoneme], _render_note: &HtsRenderNote) {}

    fn mono_labels(&self, _labels: &mut [MonoLabel]) {}
}

/// `IsSyllableVowelExtensionNote` of the renderer.
pub fn is_extension_lyric(lyric: &str) -> bool {
    lyric.starts_with('+') || lyric.starts_with('-') || lyric.starts_with('*') || lyric.starts_with('~')
}

pub struct HtsLabels {
    pub full_score: Vec<String>,
    pub mono_timing: Vec<MonoLabel>,
}

impl HtsLabels {
    pub fn write(&self, full_score_path: &Path, mono_timing_path: &Path) -> anyhow::Result<()> {
        write_lines(full_score_path, self.full_score.iter().cloned())?;
        write_lines(mono_timing_path, self.mono_timing.iter().map(|l| l.to_string()))
    }
}

/// `File.WriteAllLines`: UTF-8 without a byte order mark, each line ended by the platform newline.
pub fn write_lines(path: &Path, lines: impl IntoIterator<Item = String>) -> anyhow::Result<()> {
    let newline = if cfg!(windows) { "\r\n" } else { "\n" };
    let mut text = String::new();
    for line in lines {
        text.push_str(&line);
        text.push_str(newline);
    }
    std::fs::write(path, text).map_err(|e| anyhow::anyhow!("Could not write {}: {e}", path.display()))
}

pub struct HtsLabelWriter<'a> {
    pub dictionary: &'a HtsDictionary,
    pub g2p: &'a dyn G2p,
    pub lang: &'a str,
}

impl HtsLabelWriter<'_> {
    const KEY: i32 = 0;
    const RESOLUTION: i32 = 480;

    fn make_note(&self, hooks: &dyn HtsRenderHooks, symbols: Vec<String>, note: &HtsRenderNote, phrase: &HtsRenderPhrase, leading_ms: f64) -> HtsNote {
        let axis = phrase.time_axis;
        let start_tick = phrase.position;
        let position_tick = start_tick + note.position;
        let end_tick = position_tick + note.duration;
        let sig = axis.time_signature_at_tick(position_tick);
        let (bar, beat, _) = axis.tick_pos_to_bar_beat(position_tick);
        let is_rest = symbols.iter().any(|s| self.dictionary.is_pause_like(&s.to_lowercase()));
        let mut hts_note = HtsNote::new(
            symbols,
            sig.beat_per_bar,
            sig.beat_unit,
            bar,
            beat,
            Self::KEY,
            axis.get_bpm_at_tick(position_tick),
            note.tone,
            is_extension_lyric(&note.lyric),
            is_rest,
            if is_rest { "" } else { self.lang },
            "",
            axis.ms_between_tick_pos(start_tick as f64, position_tick as f64) + leading_ms,
            axis.ms_between_tick_pos(start_tick as f64, end_tick as f64) + leading_ms,
            position_tick,
            note.duration,
        );
        hooks.note_context(&mut hts_note, note, self.dictionary);
        hts_note
    }

    fn last_vowel_or_last<'p>(&self, phones: &[&'p HtsRenderPhone]) -> &'p HtsRenderPhone {
        phones.iter().rev().find(|p| self.g2p.is_vowel(&p.phoneme)).copied().unwrap_or(phones[phones.len() - 1])
    }

    fn padding_note(axis: &TimeAxis, tick: i32, sig_tick: i32, bpm: f64, start_ms: f64, end_ms: f64, duration_ticks: i32) -> HtsNote {
        let sig = axis.time_signature_at_tick(sig_tick);
        let (bar, beat, _) = axis.tick_pos_to_bar_beat(tick);
        HtsNote::new(vec!["pau".into()], sig.beat_per_bar, sig.beat_unit, bar, beat, Self::KEY, bpm, 0, false, true, "", "", start_ms, end_ms, tick, duration_ticks)
    }

    /// `ProcessPart`: the full score and mono timing labels of the phrase.
    pub fn process_part(&self, hooks: &dyn HtsRenderHooks, phrase: &HtsRenderPhrase, padding: HtsPadding) -> HtsLabels {
        let axis = phrase.time_axis;
        let start_tick = phrase.position;
        let end_tick = phrase.position + phrase.duration;
        let bar_ticks_start = axis.ms_pos_to_tick_pos(bar_length_ms(axis, start_tick) as f64);
        let bar_ticks_end = axis.ms_pos_to_tick_pos(bar_length_ms(axis, end_tick) as f64);
        let head_ms = padding.head_ms;
        let tail_ms = padding.tail_ms;
        let sentence_dur_ms = head_ms + phrase.end_ms - phrase.position_ms + tail_ms;
        let sentence_dur_ticks = bar_ticks_start + (end_tick - start_tick) + bar_ticks_end;
        let kind_of = |s: &str| self.dictionary.phoneme_type(s);

        let pad_tick = start_tick - bar_ticks_start;
        let mut notes = vec![Self::padding_note(axis, pad_tick, pad_tick, axis.get_bpm_at_tick(pad_tick), 0.0, head_ms, bar_ticks_start)];
        let mut phonemes = note_to_phonemes(0, &notes[0].symbols, kind_of);
        let mut mono = vec![MonoLabel { symbol: phonemes[0].symbol.clone(), start_ms: 0.0, end_ms: head_ms }];

        let mut sung: Vec<(HtsNote, usize)> = Vec::new();
        let mut last_base: Vec<&HtsRenderPhone> = Vec::new();
        for (index, note) in phrase.notes.iter().enumerate() {
            let note_phones: Vec<&HtsRenderPhone> = phrase.phones.iter().filter(|p| p.note_index == Some(note.note_index)).collect();
            if !note_phones.is_empty() {
                for phone in &note_phones {
                    let start_ms = head_ms + (phone.position_ms - phrase.position_ms);
                    let end_ms = head_ms + (phone.end_ms - phrase.position_ms);
                    let last = mono.last_mut().expect("the head label");
                    if start_ms < last.end_ms {
                        last.end_ms = start_ms;
                    }
                    mono.push(MonoLabel { symbol: phone.phoneme.clone(), start_ms, end_ms });
                }
                let symbols = note_phones.iter().map(|p| p.phoneme.clone()).collect();
                last_base = note_phones;
                sung.push((self.make_note(hooks, symbols, note, phrase, head_ms), index));
            } else if is_extension_lyric(&note.lyric) && !last_base.is_empty() {
                let extension = self.last_vowel_or_last(&last_base);
                if extension.phoneme.is_empty() {
                    continue;
                }
                let hts_note = self.make_note(hooks, vec![extension.phoneme.clone()], note, phrase, head_ms);
                let last = mono.last_mut().expect("the head label");
                if last.symbol == extension.phoneme && last.start_ms < hts_note.start_ms && hts_note.start_ms < last.end_ms {
                    last.end_ms = hts_note.start_ms;
                }
                mono.push(MonoLabel { symbol: extension.phoneme.clone(), start_ms: hts_note.start_ms, end_ms: hts_note.end_ms });
                sung.push((hts_note, index));
            }
        }
        let note_count = sung.len() as i32;
        for (i, (mut hts_note, index)) in sung.into_iter().enumerate() {
            hts_note.index = i as i32 + 1;
            hts_note.index_backwards = note_count - i as i32;
            hts_note.sentence_dur_ms = sentence_dur_ms;
            hts_note.sentence_dur_ticks = sentence_dur_ticks;
            let mut note_phonemes = note_to_phonemes(notes.len(), &hts_note.symbols, kind_of);
            hooks.phoneme_context(&mut note_phonemes, &phrase.notes[index]);
            phonemes.extend(note_phonemes);
            notes.push(hts_note);
        }

        let end_note = Self::padding_note(axis, end_tick, end_tick, axis.get_bpm_at_tick(end_tick), sentence_dur_ms - tail_ms, sentence_dur_ms, bar_ticks_end);
        phonemes.extend(note_to_phonemes(notes.len(), &end_note.symbols, kind_of));
        notes.push(end_note);
        mono.push(MonoLabel { symbol: phonemes[phonemes.len() - 1].symbol.clone(), start_ms: sentence_dur_ms - tail_ms, end_ms: sentence_dur_ms });

        let mut sentence = HtsSentence::new(notes, phonemes);
        sentence.update_resolution(Self::RESOLUTION);
        sentence.phrase.total_notes = sentence.notes.len() as i32 - 1;
        sentence.phrase.total_phonemes = sentence.phonemes.len() as i32 - 1;
        sentence.phrase.total_phrases = 1;
        sentence.link_notes();

        hooks.mono_labels(&mut mono);
        HtsLabels { full_score: sentence.dump_all(), mono_timing: mono }
    }
}

#[cfg(test)]
mod tests {
    use openutau_core::ustx::{UTempo, UTimeSignature};

    use super::*;

    struct Defaults;
    impl HtsRenderHooks for Defaults {}

    fn axis() -> TimeAxis {
        let mut axis = TimeAxis::default();
        axis.build_segments(480, &[UTimeSignature::new(0, 4, 4)], &[UTempo::new(0, 120.0)]);
        axis
    }

    fn dictionary() -> (HtsDictionary, openutau_phonemizers::g2p::G2pRef) {
        let mut dictionary = HtsDictionary::default();
        dictionary.load_conf("VOWELS=\"a,i,u,e,o,N\"\nPHONEME_CL=\"cl\"\nVOWEL_REDUCTION=\"'\"\nMACRON=\"ー\"\n");
        dictionary.load_table("か k a\nあ a\n");
        let g2p = dictionary.build_g2p().unwrap();
        (dictionary, g2p)
    }

    fn phrase(axis: &TimeAxis) -> HtsRenderPhrase<'_> {
        HtsRenderPhrase {
            time_axis: axis,
            position: 1920,
            duration: 960,
            position_ms: 1950.0,
            end_ms: 3000.0,
            notes: vec![
                HtsRenderNote { lyric: "か".into(), tone: 60, position: 0, duration: 480, note_index: 3 },
                HtsRenderNote { lyric: "+".into(), tone: 62, position: 480, duration: 480, note_index: 4 },
            ],
            phones: vec![
                HtsRenderPhone { phoneme: "k".into(), position_ms: 1950.0, end_ms: 2000.0, note_index: Some(3) },
                HtsRenderPhone { phoneme: "a".into(), position_ms: 2000.0, end_ms: 3000.0, note_index: Some(3) },
            ],
        }
    }

    #[test]
    fn padding_is_one_bar_at_each_end() {
        assert_eq!(HtsPadding::of(&axis(), 1920, 960), HtsPadding { head_ms: 2000.0, tail_ms: 2000.0 });
    }

    #[test]
    fn mono_labels_follow_the_phones_and_extend_the_last_vowel() {
        let axis = axis();
        let (dictionary, g2p) = dictionary();
        let writer = HtsLabelWriter { dictionary: &dictionary, g2p: g2p.as_ref(), lang: "JPN" };

        let labels = writer.process_part(&Defaults, &phrase(&axis), HtsPadding::of(&axis, 1920, 960));

        let mono: Vec<String> = labels.mono_timing.iter().map(|l| l.to_string()).collect();
        assert_eq!(mono, vec!["0 20000000 pau", "20000000 20500000 k", "20500000 25000000 a", "25000000 30000000 a", "30500000 50500000 pau"]);
        assert_eq!(labels.full_score.len(), 5);
        assert!(labels.full_score[1].starts_with("20000000 25000000 c@xx^pau-k+a=a_xx%xx^xx_xx~xx-1!2[xx$1]xx/A:xx-xx-xx@xx~xx/B:2_1_1@JPN|0/C:1+1+1@JPN&xx/"), "{}", labels.full_score[1]);
        assert!(labels.full_score[3].contains("/B:1_1_1@JPN|xx/"), "{}", labels.full_score[3]);
        assert!(labels.full_score[4].starts_with("30500000 50500000 p@a^a-pau+xx=xx"), "{}", labels.full_score[4]);
        assert!(labels.full_score[4].ends_with("/G:4_5/H:xx_xx/I:xx_xx/J:1~2@1"), "{}", labels.full_score[4]);
    }

    #[test]
    fn mono_times_are_written_in_100ns() {
        assert_eq!(MonoLabel { symbol: "a".into(), start_ms: 1.5, end_ms: 2.0 }.to_string(), "15000 20000 a");
    }
}
