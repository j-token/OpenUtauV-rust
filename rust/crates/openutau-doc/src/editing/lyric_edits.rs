use std::collections::VecDeque;

use openutau_core::ustx::{abbr, NoteId, PartId};

use super::{note_of, part_of, target_notes, BatchEdit};
use crate::commands::{ChangeNoteLyricCommand, SetNoteExpressionCommand};
use crate::phonemizer_runner::split_phonetic_hint;
use crate::DocManager;

const BATCH_LYRIC: &str = "command.batch.lyric";

/// Length of a `[A-G](#|b)?[1-7]` match at `i`.
fn tone_name_len(chars: &[char], i: usize) -> Option<usize> {
    if !matches!(chars.get(i), Some('A'..='G')) {
        return None;
    }
    let is_octave = |j: usize| matches!(chars.get(j), Some('1'..='7'));
    if matches!(chars.get(i + 1), Some('#' | 'b')) && is_octave(i + 2) {
        Some(3)
    } else if is_octave(i + 1) {
        Some(2)
    } else {
        None
    }
}

/// Removes every `[A-G](#|b)?[1-7]`, with a leading `_` when `with_underscore`.
fn remove_tone_names(text: &str, with_underscore: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if with_underscore && chars[i] == '_' {
            if let Some(len) = tone_name_len(&chars, i + 1) {
                i += 1 + len;
                continue;
            }
        }
        if let Some(len) = tone_name_len(&chars, i) {
            i += len;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The lyric transforms of the original's `SingleNoteLyricEdit` subclasses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricTransform {
    /// "a あ", "a R" or "- あ" become their last part.
    JapaneseVcvToCv,
    /// Removes suffixes like "C4", "C#4" or "Cb4".
    RemoveToneSuffix,
    RemoveLetterSuffix,
    RemovePhoneticHint,
    DashToPlus,
    DashToPlusTilda,
}

impl LyricTransform {
    pub fn name(self) -> &'static str {
        match self {
            LyricTransform::JapaneseVcvToCv => "pianoroll.menu.lyrics.javcvtocv",
            LyricTransform::RemoveToneSuffix => "pianoroll.menu.lyrics.removetonesuffix",
            LyricTransform::RemoveLetterSuffix => "pianoroll.menu.lyrics.removelettersuffix",
            LyricTransform::RemovePhoneticHint => "pianoroll.menu.lyrics.removephonetichint",
            LyricTransform::DashToPlus => "pianoroll.menu.lyrics.dashtoplus",
            LyricTransform::DashToPlusTilda => "pianoroll.menu.lyrics.dashtoplustilda",
        }
    }

    pub fn transform(self, lyric: &str) -> String {
        match self {
            LyricTransform::JapaneseVcvToCv => {
                let units: Vec<u16> = lyric.encode_utf16().collect();
                if units.len() > 2 && units[1] == b' ' as u16 {
                    String::from_utf16_lossy(&units[2..])
                } else {
                    lyric.to_string()
                }
            }
            LyricTransform::RemoveToneSuffix => {
                let chars: Vec<char> = lyric.chars().collect();
                let has_suffix = (1..chars.len()).any(|i| tone_name_len(&chars, i).is_some());
                if has_suffix {
                    remove_tone_names(lyric, true)
                } else {
                    lyric.to_string()
                }
            }
            LyricTransform::RemoveLetterSuffix => {
                let should_remove = |c: char| (c == '_' || c.is_ascii_alphabetic()) && c != 'R' && c != 'r';
                lyric.trim_end_matches(should_remove).to_string()
            }
            LyricTransform::RemovePhoneticHint => {
                let (text, _) = split_phonetic_hint(lyric);
                if text.is_empty() {
                    lyric.to_string()
                } else {
                    text
                }
            }
            LyricTransform::DashToPlus if lyric == "-" => "+".into(),
            LyricTransform::DashToPlusTilda if lyric == "-" => "+~".into(),
            LyricTransform::DashToPlus | LyricTransform::DashToPlusTilda => lyric.to_string(),
        }
    }
}

fn change_lyrics(doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId], transform: impl Fn(&str) -> String) {
    let notes = target_notes(doc, part_id, selected_notes);
    if notes.is_empty() {
        return;
    }
    let lyrics = notes
        .iter()
        .map(|&id| note_of(doc, part_id, id).map(|n| transform(&n.lyric)).unwrap_or_default())
        .collect();
    let command = ChangeNoteLyricCommand::new(doc.project(), part_id, notes, lyrics);
    doc.start_undo_group(Some(BATCH_LYRIC), true);
    doc.execute(Box::new(command));
    doc.end_undo_group();
}

pub struct SingleNoteLyricEdit(pub LyricTransform);

impl BatchEdit for SingleNoteLyricEdit {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        change_lyrics(doc, part_id, selected_notes, |lyric| self.0.transform(lyric));
    }
}

/// A lyric edit with a transform from another crate, e.g. romaji to hiragana.
pub struct CustomLyricEdit {
    pub name: String,
    pub transform: Box<dyn Fn(&str) -> String>,
}

impl BatchEdit for CustomLyricEdit {
    fn name(&self) -> &str {
        &self.name
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        change_lyrics(doc, part_id, selected_notes, |lyric| (self.transform)(lyric));
    }
}

pub struct MoveSuffixToVoiceColor;

impl BatchEdit for MoveSuffixToVoiceColor {
    fn name(&self) -> &str {
        "pianoroll.menu.lyrics.movesuffixtovoicecolor"
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        let notes = target_notes(doc, part_id, selected_notes);
        if notes.is_empty() {
            return;
        }
        let Some(track) = part_of(doc, part_id).and_then(|p| doc.project().tracks.get(p.track_no)) else {
            return;
        };
        let Some(options) = track.voice_color_exp.as_ref().map(|e| e.option_list().to_vec()).filter(|o| !o.is_empty())
        else {
            return;
        };
        let Some(singer) = track.singer_ref.clone() else {
            return;
        };

        let mut colors: Vec<(i32, String)> = Vec::new();
        for subbank in singer.subbanks() {
            let clr_index = options.iter().position(|o| *o == subbank.color).map_or(-1, |i| i as i32);
            let value = remove_tone_names(&subbank.suffix.replace('_', ""), false);
            match colors.iter_mut().find(|(i, _)| *i == clr_index) {
                Some((_, trigger)) => {
                    *trigger = trigger.chars().zip(value.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
                }
                None => colors.push((clr_index, value)),
            }
        }
        let mut suffixes: Vec<String> = colors.iter().map(|(_, s)| s.clone()).collect();
        if let Some(empty) = suffixes.iter().position(String::is_empty) {
            suffixes.remove(empty);
        }
        suffixes.sort_by_key(|s| std::cmp::Reverse(utf16_len(s)));

        doc.start_undo_group(Some(BATCH_LYRIC), true);
        for id in notes {
            let Some(lyric) = note_of(doc, part_id, id).map(|n| n.lyric.clone()) else {
                continue;
            };
            let Some(suffix) = suffixes.iter().find(|s| lyric.contains(s.as_str())) else {
                continue;
            };
            let stem = lyric.split(suffix.as_str()).next().unwrap_or_default().to_string();
            let command = ChangeNoteLyricCommand::single(doc.project(), part_id, id, stem);
            doc.execute(Box::new(command));
            let index = colors.iter().find(|(_, s)| s == suffix).map_or(0, |(i, _)| *i);
            let command = SetNoteExpressionCommand::new(doc.project(), part_id, id, abbr::CLR, vec![Some(index as f32)]);
            doc.execute(Box::new(command));
        }
        doc.end_undo_group();
    }
}

/// Appends the phonemes the phonemizer gave each note as its phonetic hint.
#[derive(Default)]
pub struct AddPhoneticHints;

impl BatchEdit for AddPhoneticHints {
    fn name(&self) -> &str {
        "pianoroll.menu.lyrics.addphonetichints"
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        let notes = target_notes(doc, part_id, selected_notes);
        if notes.is_empty() {
            return;
        }
        if !part_of(doc, part_id).is_some_and(|p| p.phonemes_up_to_date()) {
            return;
        }
        doc.start_undo_group(Some(BATCH_LYRIC), true);
        for id in notes {
            let Some(part) = part_of(doc, part_id) else {
                break;
            };
            let Some(index) = part.notes.iter().position(|n| n.id == id) else {
                continue;
            };
            let note = &part.notes[index];
            if split_phonetic_hint(&note.lyric).1.is_some() || note.lyric.starts_with('+') {
                continue;
            }
            let mut phonemes: Vec<_> = part.phonemes.iter().filter(|p| p.parent == Some(index)).collect();
            phonemes.sort_by_key(|p| p.position);
            let phonemes: Vec<&str> =
                phonemes.iter().map(|p| p.raw_phoneme.as_str()).filter(|p| !p.trim().is_empty()).collect();
            if phonemes.is_empty() {
                continue;
            }
            let lyric = format!("{} [{}]", note.lyric, phonemes.join(" "));
            let command = ChangeNoteLyricCommand::single(doc.project(), part_id, id, lyric);
            doc.execute(Box::new(command));
        }
        doc.end_undo_group();
    }
}

pub struct InsertSlur;

impl BatchEdit for InsertSlur {
    fn name(&self) -> &str {
        "pianoroll.menu.lyrics.insertslur"
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        let Some(start_pos) = selected_notes.first().and_then(|&id| note_of(doc, part_id, id)).map(|n| n.position) else {
            return;
        };
        let following: Vec<NoteId> = part_of(doc, part_id)
            .map(|p| p.notes.iter().filter(|n| n.position >= start_pos).map(|n| n.id).collect())
            .unwrap_or_default();
        let mut lyrics = VecDeque::new();
        doc.start_undo_group(Some(BATCH_LYRIC), true);
        for id in following {
            let Some(lyric) = note_of(doc, part_id, id).map(|n| n.lyric.clone()) else {
                continue;
            };
            lyrics.push_back(lyric);
            let new_lyric = if selected_notes.contains(&id) { "+~".to_string() } else { lyrics.pop_front().unwrap_or_default() };
            let command = ChangeNoteLyricCommand::single(doc.project(), part_id, id, new_lyric);
            doc.execute(Box::new(command));
        }
        doc.end_undo_group();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_tone_suffix_strips_pitch_names_after_the_text() {
        assert_eq!(LyricTransform::RemoveToneSuffix.transform("a_C#4"), "a");
        assert_eq!(LyricTransform::RemoveToneSuffix.transform("kaD4"), "ka");
        assert_eq!(LyricTransform::RemoveToneSuffix.transform("C4"), "C4");
    }

    #[test]
    fn remove_letter_suffix_keeps_r() {
        assert_eq!(LyricTransform::RemoveLetterSuffix.transform("あ_soft"), "あ");
        assert_eq!(LyricTransform::RemoveLetterSuffix.transform("あR"), "あR");
    }

    #[test]
    fn vcv_to_cv_cuts_the_leading_vowel() {
        assert_eq!(LyricTransform::JapaneseVcvToCv.transform("a か"), "か");
        assert_eq!(LyricTransform::JapaneseVcvToCv.transform("か"), "か");
    }

    #[test]
    fn remove_phonetic_hint_keeps_hint_only_lyrics() {
        assert_eq!(LyricTransform::RemovePhoneticHint.transform("read[r iy d]"), "read");
        assert_eq!(LyricTransform::RemovePhoneticHint.transform("[r iy d]"), "[r iy d]");
    }
}
