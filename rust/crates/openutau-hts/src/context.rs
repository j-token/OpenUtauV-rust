//! `HTS`, `HTSContextBuilder`, `HTSPhoneme`, `HTSNote` and `HTSPhrase` (C# `Util/HTS.cs`), after
//! utaupy.hts (<https://github.com/oatsu-gh/utaupy/blob/master/utaupy/hts.py>).
//!
//! HTS labels write b instead of #, and "xx" means null. Notes link to their neighbours by index
//! into the sentence's notes; a phoneme's neighbours are the phonemes beside it in the list.

use openutau_core::util::TimeAxis;

use crate::util::round;

const KEYS_IN_OCTAVE: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

const NAME_IN_OCTAVE: [(&str, i32); 17] = [
    ("C", 0),
    ("C#", 1),
    ("Db", 1),
    ("D", 2),
    ("D#", 3),
    ("Eb", 3),
    ("E", 4),
    ("F", 5),
    ("F#", 6),
    ("Gb", 6),
    ("G", 7),
    ("G#", 8),
    ("Ab", 8),
    ("A", 9),
    ("A#", 10),
    ("Bb", 10),
    ("B", 11),
];

const P_FORMAT: &str = "{0}@{1}^{2}-{3}+{4}={5}_{6}%{7}^{8}_{9}~{10}-{11}!{12}[{13}${14}]{15}";
const A_FORMAT: &str = "/A:{0}-{1}-{2}@{3}~{4}";
const B_FORMAT: &str = "/B:{0}_{1}_{2}@{3}|{4}";
const C_FORMAT: &str = "/C:{0}+{1}+{2}@{3}&{4}";
const D_FORMAT: &str = "/D:{0}!{1}#{2}${3}%{4}|{5}&{6};{7}-{8}";
const E_FORMAT: &str = "/E:{0}]{1}^{2}={3}~{4}!{5}@{6}#{7}+{8}]{9}${10}|{11}[{12}&{13}]{14}={15}^{16}~{17}#{18}_{19};{20}${21}&{22}%{23}[{24}|{25}]{26}-{27}^{28}+{29}~{30}={31}@{32}${33}!{34}%{35}#{36}|{37}|{38}-{39}&{40}&{41}+{42}[{43};{44}]{45};{46}~{47}~{48}^{49}^{50}@{51}[{52}#{53}={54}!{55}~{56}+{57}!{58}^{59}";
const F_FORMAT: &str = "/F:{0}#{1}#{2}-{3}${4}${5}+{6}%{7};{8}";
const G_FORMAT: &str = "/G:{0}_{1}";
const H_FORMAT: &str = "/H:{0}_{1}";
const I_FORMAT: &str = "/I:{0}_{1}";
const J_FORMAT: &str = "/J:{0}~{1}@{2}";

/// .NET `String.Format` with numbered items only.
pub fn format_indexed(template: &str, values: &[String]) -> String {
    let mut result = String::with_capacity(template.len() * 2);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        result.push_str(&rest[..start]);
        let end = start + rest[start..].find('}').expect("templates close every item");
        let index: usize = rest[start + 1..end].parse().expect("templates number every item");
        result.push_str(&values[index]);
        rest = &rest[end + 1..];
    }
    result.push_str(rest);
    result
}

pub fn xx(count: usize) -> Vec<String> {
    vec!["xx".to_string(); count]
}

pub fn tone_name(note_num: i32) -> String {
    if note_num < 0 {
        return String::new();
    }
    format!("{}{}", KEYS_IN_OCTAVE[(note_num % 12) as usize], note_num / 12 - 1)
}

pub fn octave_num(note_num: i32) -> String {
    if note_num < 0 {
        return String::new();
    }
    (note_num / 12 - 1).to_string()
}

/// The tone of a name like "C4" or "Db3", -1 if it is not one.
pub fn name_to_tone(name: &str) -> i32 {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() < 2 {
        return -1;
    }
    let key_length = if chars[1] == '#' || chars[1] == 'b' { 2 } else { 1 };
    let key: String = chars[..key_length].iter().collect();
    let octave: String = chars[key_length..].iter().collect();
    let Ok(octave) = octave.parse::<i32>() else {
        return -1;
    };
    let Some(&(_, in_octave)) = NAME_IN_OCTAVE.iter().find(|(k, _)| *k == key) else {
        return -1;
    };
    12 * (octave + 1) + in_octave
}

/// "p" for positive or zero and "m" for negative.
pub fn write_int(value: i32) -> String {
    format!("{}{}", if value >= 0 { "p" } else { "m" }, value.unsigned_abs())
}

fn or_xx<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| "xx".to_string(), |v| v.to_string())
}

#[derive(Clone, Debug)]
pub struct HtsPhoneme {
    pub symbol: String,
    pub flag1: String,
    pub flag2: String,
    /// Index of the parent note in the sentence.
    pub note: usize,
    /// v: vowel, c: consonant, p: pause, s: silence, b: break.
    pub kind: String,
    /// Number of phonemes before this one in the note, plus 1.
    pub position: i32,
    /// Number of phonemes after this one in the note, plus 1.
    pub position_backward: i32,
    /// Distances to the vowels of the note; 0 means null.
    pub prev_vowel_distance: i32,
    pub next_vowel_distance: i32,
}

impl HtsPhoneme {
    pub fn new(symbol: &str, note: usize) -> Self {
        HtsPhoneme {
            symbol: symbol.into(),
            flag1: "xx".into(),
            flag2: "xx".into(),
            note,
            kind: "xx".into(),
            position: 1,
            position_backward: 1,
            prev_vowel_distance: 0,
            next_vowel_distance: 0,
        }
    }
}

/// `HTSNoteToPhonemes`: the phonemes of a note, typed by `kind_of`, with their positions and
/// distances to the note's vowels.
pub fn note_to_phonemes(note: usize, symbols: &[String], kind_of: impl Fn(&str) -> &'static str) -> Vec<HtsPhoneme> {
    let count = symbols.len() as i32;
    let mut phonemes: Vec<HtsPhoneme> = symbols.iter().map(|s| HtsPhoneme::new(s, note)).collect();
    for (i, phoneme) in phonemes.iter_mut().enumerate() {
        phoneme.kind = kind_of(&phoneme.symbol).to_string();
        phoneme.position = i as i32 + 1;
        phoneme.position_backward = count - i as i32;
    }
    for i in 1..phonemes.len() {
        if phonemes[i].kind == "c" {
            let prev = &phonemes[i - 1];
            phonemes[i].prev_vowel_distance = if prev.kind == "v" {
                1
            } else if prev.prev_vowel_distance > 0 {
                prev.prev_vowel_distance + 1
            } else {
                0
            };
        }
    }
    for i in (0..phonemes.len().saturating_sub(1)).rev() {
        if phonemes[i].kind == "c" {
            let next = &phonemes[i + 1];
            phonemes[i].next_vowel_distance = if next.kind == "v" {
                1
            } else if next.next_vowel_distance > 0 {
                next.next_vowel_distance + 1
            } else {
                0
            };
        }
    }
    phonemes
}

#[derive(Clone, Debug)]
pub struct HtsNote {
    pub start_ms: f64,
    pub end_ms: f64,
    pub position_ticks: i32,
    pub duration_ticks: i32,
    /// Index of this note in the sentence.
    pub index: i32,
    pub index_backwards: i32,
    pub sentence_dur_ms: f64,
    pub sentence_dur_ticks: i32,
    pub beat_per_bar: i32,
    pub beat_unit: i32,
    /// Bar number in the sentence, starting from 1.
    pub position_bar: i32,
    /// Unit number in the bar, starting from 1.
    pub position_beat: i32,
    pub key: f64,
    pub bpm: f64,
    pub tone: i32,
    pub is_slur: bool,
    pub is_rest: bool,
    pub symbols: Vec<String>,
    pub lang: String,
    pub lang_dependent: String,
    pub accent: String,
    pub prev: Option<usize>,
    pub next: Option<usize>,

    measure_index_forward: Option<i32>,
    measure_ms_forward: Option<f64>,
    measure_tick_forward: Option<i32>,
    measure_percent_forward: Option<i32>,
    measure_index_backward: Option<i32>,
    measure_ms_backward: Option<f64>,
    measure_tick_backward: Option<i32>,
    measure_percent_backward: Option<i32>,
    accent_index_forward: Option<i32>,
    accent_ms_forward: Option<f64>,
    accent_tick_forward: Option<i32>,
    accent_index_backward: Option<i32>,
    accent_ms_backward: Option<f64>,
    accent_tick_backward: Option<i32>,
}

impl HtsNote {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        symbols: Vec<String>,
        beat_per_bar: i32,
        beat_unit: i32,
        position_bar: i32,
        position_beat: i32,
        key: i32,
        bpm: f64,
        tone: i32,
        is_slur: bool,
        is_rest: bool,
        lang: &str,
        accent: &str,
        start_ms: f64,
        end_ms: f64,
        position_ticks: i32,
        duration_ticks: i32,
    ) -> Self {
        HtsNote {
            start_ms,
            end_ms,
            position_ticks,
            duration_ticks,
            index: 0,
            index_backwards: 0,
            sentence_dur_ms: 0.0,
            sentence_dur_ticks: 0,
            beat_per_bar,
            beat_unit,
            position_bar,
            position_beat,
            key: key as f64,
            bpm,
            tone,
            is_slur,
            is_rest,
            symbols,
            lang: lang.into(),
            lang_dependent: "xx".into(),
            accent: accent.into(),
            prev: None,
            next: None,
            measure_index_forward: None,
            measure_ms_forward: None,
            measure_tick_forward: None,
            measure_percent_forward: None,
            measure_index_backward: None,
            measure_ms_backward: None,
            measure_tick_backward: None,
            measure_percent_backward: None,
            accent_index_forward: None,
            accent_ms_forward: None,
            accent_tick_forward: None,
            accent_index_backward: None,
            accent_ms_backward: None,
            accent_tick_backward: None,
        }
    }

    pub fn duration_ms(&self) -> f64 {
        self.end_ms - self.start_ms
    }

    fn b(&self) -> Vec<String> {
        vec![
            self.symbols.len().to_string(),
            "1".into(),
            "1".into(),
            if self.lang.is_empty() { "xx".into() } else { self.lang.clone() },
            self.lang_dependent.clone(),
        ]
    }

    fn clear_derived(&mut self) {
        self.accent_index_forward = None;
        self.accent_ms_forward = None;
        self.accent_tick_forward = None;
        self.accent_index_backward = None;
        self.accent_ms_backward = None;
        self.accent_tick_backward = None;
        self.measure_index_forward = None;
        self.measure_ms_forward = None;
        self.measure_tick_forward = None;
        self.measure_percent_forward = None;
        self.measure_index_backward = None;
        self.measure_ms_backward = None;
        self.measure_tick_backward = None;
        self.measure_percent_backward = None;
    }
}

/// The phrase-level values of a sentence. Sentences are one phrase with no neighbours.
#[derive(Clone, Debug)]
pub struct HtsPhrase {
    pub resolution: i32,
    pub total_phrases: i32,
    pub total_notes: i32,
    pub total_phonemes: i32,
}

impl Default for HtsPhrase {
    fn default() -> Self {
        HtsPhrase { resolution: 480, total_phrases: 0, total_notes: 0, total_phonemes: 0 }
    }
}

/// The notes and phonemes of one sentence, as one `HTSPhrase`.
#[derive(Clone, Debug)]
pub struct HtsSentence {
    pub notes: Vec<HtsNote>,
    pub phonemes: Vec<HtsPhoneme>,
    pub phrase: HtsPhrase,
}

impl HtsSentence {
    pub fn new(notes: Vec<HtsNote>, phonemes: Vec<HtsPhoneme>) -> Self {
        let mut sentence = HtsSentence { notes, phonemes, phrase: HtsPhrase::default() };
        sentence.recalculate_derived_contexts();
        sentence
    }

    pub fn update_resolution(&mut self, resolution: i32) {
        self.phrase.resolution = resolution;
        self.recalculate_derived_contexts();
    }

    /// Links every note to the notes beside it.
    pub fn link_notes(&mut self) {
        let count = self.notes.len();
        for (i, note) in self.notes.iter_mut().enumerate() {
            note.prev = i.checked_sub(1);
            note.next = (i + 1 < count).then_some(i + 1);
        }
    }

    fn ticks_per_96th(&self) -> i32 {
        if self.phrase.resolution > 0 {
            self.phrase.resolution / 24
        } else {
            0
        }
    }

    fn recalculate_derived_contexts(&mut self) {
        let notes = &mut self.notes;
        for note in notes.iter_mut() {
            note.clear_derived();
        }

        let mut index_sum = 0;
        let mut ms_sum = 0.0;
        let mut tick_sum = 0;
        for note in notes.iter_mut() {
            if note.is_rest {
                index_sum = 0;
                ms_sum = 0.0;
                tick_sum = 0;
            } else if !note.accent.is_empty() {
                note.accent_index_forward = Some(0);
                note.accent_ms_forward = Some(0.0);
                note.accent_tick_forward = Some(0);
                index_sum = 1;
                ms_sum = note.duration_ms();
                tick_sum = note.duration_ticks;
            } else {
                if index_sum != 0 {
                    note.accent_index_forward = Some(index_sum);
                    index_sum += 1;
                }
                if ms_sum != 0.0 {
                    note.accent_ms_forward = Some(ms_sum);
                    ms_sum += note.duration_ms();
                }
                if tick_sum != 0 {
                    note.accent_tick_forward = Some(tick_sum);
                    tick_sum += note.duration_ticks;
                }
            }
        }

        let mut index_sum = 0;
        let mut ms_sum = 0.0f64;
        let mut tick_sum = 0;
        let mut last_index = 0;
        let mut last_ms = 0.0f64;
        let mut last_ticks = 0;
        for note in notes.iter_mut().rev() {
            if note.is_rest {
                index_sum = 0;
                ms_sum = 0.0;
                tick_sum = 0;
                last_index = 0;
                last_ms = 0.0;
                last_ticks = 0;
            } else if !note.accent.is_empty() {
                note.accent_index_backward = Some((index_sum - last_index).max(0));
                note.accent_ms_backward = Some((ms_sum - last_ms).max(0.0));
                note.accent_tick_backward = Some((tick_sum - last_ticks).max(0));
                last_index = 1;
                last_ms = note.duration_ms();
                last_ticks = note.duration_ticks;
                index_sum = 1;
                ms_sum = note.duration_ms();
                tick_sum = note.duration_ticks;
            } else {
                if index_sum != 0 {
                    note.accent_index_backward = Some(index_sum);
                    index_sum += 1;
                }
                if ms_sum != 0.0 {
                    note.accent_ms_backward = Some(ms_sum);
                    ms_sum += note.duration_ms();
                }
                if tick_sum != 0 {
                    note.accent_tick_backward = Some(tick_sum);
                    tick_sum += note.duration_ticks;
                }
            }
        }

        let ticks_per_96th = if self.phrase.resolution > 0 { self.phrase.resolution / 24 } else { 0 };
        let to_96th = |ticks: i32| if ticks_per_96th > 0 { round(ticks as f64 / ticks_per_96th as f64) as i32 } else { 0 };
        let mut bars: Vec<i32> = notes.iter().map(|n| n.position_bar).collect();
        bars.sort_unstable();
        bars.dedup();
        for bar in bars {
            let mut group: Vec<usize> = (0..notes.len()).filter(|&i| notes[i].position_bar == bar).collect();
            group.sort_by_key(|&i| notes[i].position_ticks);
            let count = group.len() as i32;
            let percent = |index: i32| if count > 1 { index * 100 / (count - 1) } else { 0 };
            let mut ms = 0.0;
            let mut ticks = 0;
            for (k, &i) in group.iter().enumerate() {
                let note = &mut notes[i];
                note.measure_index_forward = Some(k as i32 + 1);
                note.measure_ms_forward = Some(round(ms / 100.0));
                note.measure_tick_forward = Some(to_96th(ticks));
                note.measure_percent_forward = Some(percent(k as i32));
                ms += note.duration_ms();
                ticks += note.duration_ticks;
            }
            let mut ms = 0.0;
            let mut ticks = 0;
            for (k, &i) in group.iter().enumerate().rev() {
                let note = &mut notes[i];
                let backward_index = count - k as i32;
                note.measure_index_backward = Some(backward_index);
                note.measure_ms_backward = Some(round(ms / 100.0));
                note.measure_tick_backward = Some(to_96th(ticks));
                note.measure_percent_backward = Some(percent(backward_index - 1));
                ms += note.duration_ms();
                ticks += note.duration_ticks;
            }
        }
    }

    fn neighbour(&self, index: Option<usize>) -> Option<&HtsNote> {
        index.map(|i| &self.notes[i])
    }

    fn a(&self, note: &HtsNote) -> Vec<String> {
        self.neighbour(note.prev).filter(|n| !n.is_rest).map_or_else(|| xx(5), HtsNote::b)
    }

    fn c(&self, note: &HtsNote) -> Vec<String> {
        self.neighbour(note.next).filter(|n| !n.is_rest).map_or_else(|| xx(5), HtsNote::b)
    }

    fn d(&self, note: &HtsNote) -> Vec<String> {
        self.neighbour(note.prev).filter(|n| !n.is_rest).map_or_else(|| xx(60), |n| self.e(n))
    }

    fn f(&self, note: &HtsNote) -> Vec<String> {
        self.neighbour(note.next).filter(|n| !n.is_rest).map_or_else(|| xx(60), |n| self.e(n))
    }

    fn e(&self, note: &HtsNote) -> Vec<String> {
        let mut result = xx(60);
        result[0] = if note.is_rest { "xx".into() } else { tone_name(note.tone) };
        result[1] = if note.is_rest { "xx".into() } else { octave_num(note.tone) };
        result[2] = (round(note.key) as i32).to_string();
        result[3] = format!("{}/{}", note.beat_per_bar, note.beat_unit);
        result[4] = (round(note.bpm) as i32).to_string();
        result[5] = "1".into();

        let ticks_per_96th = self.ticks_per_96th();
        let length_cs = (round(note.duration_ms() / 10.0) as i32).max(0);
        let length_96 = if ticks_per_96th > 0 { round(note.duration_ticks as f64 / ticks_per_96th as f64) as i32 } else { 0 };
        result[6] = length_cs.to_string();
        result[7] = length_96.to_string();

        result[9] = or_xx(note.measure_index_forward);
        result[10] = or_xx(note.measure_index_backward);
        result[11] = or_xx(note.measure_ms_forward.map(|v| round(v) as i32));
        result[12] = or_xx(note.measure_ms_backward.map(|v| round(v) as i32));
        result[13] = or_xx(note.measure_tick_forward);
        result[14] = or_xx(note.measure_tick_backward);
        result[15] = or_xx(note.measure_percent_forward);
        result[16] = or_xx(note.measure_percent_backward);

        if !note.is_rest {
            result[17] = or_xx(Some(note.index).filter(|&i| i > 0));
            result[18] = or_xx(Some(note.index_backwards).filter(|&i| i > 0));
            result[19] = (round(note.start_ms / 10.0) as i32).to_string();
            result[20] = (round((note.sentence_dur_ms - note.start_ms) / 10.0) as i32).to_string();

            if ticks_per_96th > 0 && note.index > 0 {
                let first = self.notes.iter().map(|n| n.position_ticks).min().unwrap_or(note.position_ticks);
                let last = self.notes.iter().map(|n| n.position_ticks).max().unwrap_or(note.position_ticks);
                let forward = (note.position_ticks - first).max(0);
                let backward = (last - note.position_ticks).max(0);
                result[21] = ((forward + ticks_per_96th / 2) / ticks_per_96th).to_string();
                result[22] = ((backward + ticks_per_96th / 2) / ticks_per_96th).to_string();
            } else {
                result[21] = "xx".into();
                result[22] = "xx".into();
            }

            let total_notes = self.phrase.total_notes;
            if total_notes > 1 {
                result[23] = ((note.index - 1) * 100 / (total_notes - 1)).to_string();
                result[24] = ((note.index_backwards - 1) * 100 / (total_notes - 1)).to_string();
            } else {
                result[23] = "xx".into();
                result[24] = "xx".into();
            }
        }

        let slur_with = |neighbour: Option<&HtsNote>| neighbour.map_or("0", |n| if n.is_slur && note.is_slur { "1" } else { "0" });
        result[25] = slur_with(self.neighbour(note.prev)).into();
        result[26] = slur_with(self.neighbour(note.next)).into();
        result[27] = "n".into();
        result[28] = or_xx(note.accent_index_backward);
        result[29] = or_xx(note.accent_index_forward);
        result[30] = or_xx(note.accent_ms_backward.map(|v| round(v / 10.0) as i32));
        result[31] = or_xx(note.accent_ms_forward.map(|v| round(v / 10.0) as i32));
        let ticks_to_96th = |ticks: Option<i32>| ticks.filter(|_| ticks_per_96th > 0).map(|t| round(t as f64 / ticks_per_96th as f64) as i32);
        result[32] = or_xx(ticks_to_96th(note.accent_tick_backward));
        result[33] = or_xx(ticks_to_96th(note.accent_tick_forward));

        let interval = |neighbour: Option<&HtsNote>| match neighbour {
            Some(n) if !n.is_rest && n.tone > 0 => write_int(n.tone - note.tone),
            _ => "xx".into(),
        };
        if !note.is_rest && note.tone > 0 {
            result[56] = interval(self.neighbour(note.prev));
            result[57] = interval(self.neighbour(note.next));
        } else {
            result[56] = "xx".into();
            result[57] = "xx".into();
        }
        result
    }

    fn phrase_h(&self) -> Vec<String> {
        vec![self.notes.len().to_string(), self.notes.iter().map(|n| n.symbols.len()).sum::<usize>().to_string()]
    }

    fn h(&self, note: &HtsNote) -> Vec<String> {
        if note.is_rest {
            xx(2)
        } else {
            self.phrase_h()
        }
    }

    fn g(&self, note: &HtsNote) -> Vec<String> {
        match self.neighbour(note.prev) {
            Some(prev) if note.is_rest => self.h(prev),
            _ => xx(2),
        }
    }

    fn i(&self, note: &HtsNote) -> Vec<String> {
        match self.neighbour(note.next) {
            Some(next) if note.is_rest => self.h(next),
            _ => xx(2),
        }
    }

    fn j(&self) -> Vec<String> {
        let bar_count = match (self.notes.first(), self.notes.last()) {
            (Some(first), Some(last)) => last.position_bar - first.position_bar + 1,
            _ => 0,
        };
        let per_bar = |total: i32| if bar_count > 0 { (total / bar_count).to_string() } else { "xx".into() };
        vec![per_bar(self.phrase.total_notes), per_bar(self.phrase.total_phonemes), self.phrase.total_phrases.to_string()]
    }

    fn p(&self, i: usize) -> Vec<String> {
        let phoneme = &self.phonemes[i];
        let at = |offset: isize| i.checked_add_signed(offset).and_then(|j| self.phonemes.get(j));
        let symbol = |offset: isize| at(offset).map_or_else(|| "xx".to_string(), |p| p.symbol.clone());
        let flag = |offset: isize| at(offset).map_or_else(|| "xx".to_string(), |p| p.flag1.clone());
        let distance = |d: i32| if d == 0 { "xx".to_string() } else { d.to_string() };
        vec![
            phoneme.kind.clone(),
            symbol(-2),
            symbol(-1),
            phoneme.symbol.clone(),
            symbol(1),
            symbol(2),
            flag(-2),
            flag(-1),
            phoneme.flag1.clone(),
            flag(1),
            flag(2),
            phoneme.position.to_string(),
            phoneme.position_backward.to_string(),
            distance(phoneme.prev_vowel_distance),
            distance(phoneme.next_vowel_distance),
            phoneme.flag2.clone(),
        ]
    }

    /// `HTSPhoneme.dump`: the label line of the i-th phoneme, times in 100 ns.
    pub fn dump(&self, i: usize) -> String {
        let note = &self.notes[self.phonemes[i].note];
        let start = round(note.start_ms * 10000.0) as i64;
        let end = round(note.end_ms * 10000.0) as i64;
        [
            format!("{start} {end} "),
            format_indexed(P_FORMAT, &self.p(i)),
            format_indexed(A_FORMAT, &self.a(note)),
            format_indexed(B_FORMAT, &note.b()),
            format_indexed(C_FORMAT, &self.c(note)),
            format_indexed(D_FORMAT, &self.d(note)),
            format_indexed(E_FORMAT, &self.e(note)),
            format_indexed(F_FORMAT, &self.f(note)),
            format_indexed(G_FORMAT, &self.g(note)),
            format_indexed(H_FORMAT, &self.h(note)),
            format_indexed(I_FORMAT, &self.i(note)),
            format_indexed(J_FORMAT, &self.j()),
        ]
        .concat()
    }

    pub fn dump_all(&self) -> Vec<String> {
        (0..self.phonemes.len()).map(|i| self.dump(i)).collect()
    }
}

/// `HTSContextBuilder.HasPauseLikePhoneme`.
pub fn has_pause_like_phoneme(symbols: &[String], is_pause_like: impl Fn(&str) -> bool) -> bool {
    symbols.iter().any(|s| is_pause_like(&s.to_lowercase()))
}

/// `HTSContextBuilder.BuildNote`: a note of the score, its times in ms from the phrase start.
#[allow(clippy::too_many_arguments)]
pub fn build_note(
    symbols: Vec<String>,
    tone: i32,
    is_slur: bool,
    lang: &str,
    key: i32,
    time_axis: &TimeAxis,
    note_start_tick: i32,
    note_end_tick: i32,
    phrase_start_tick: i32,
    start_ms_offset: i32,
    is_pause_like: impl Fn(&str) -> bool,
) -> HtsNote {
    let sig = time_axis.time_signature_at_tick(note_start_tick);
    let (bar, beat, _) = time_axis.tick_pos_to_bar_beat(note_start_tick);
    let is_rest = has_pause_like_phoneme(&symbols, is_pause_like);
    let start_ms = time_axis.ms_between_tick_pos(phrase_start_tick as f64, note_start_tick as f64) as i32 + start_ms_offset;
    let end_ms = time_axis.ms_between_tick_pos(phrase_start_tick as f64, note_end_tick as f64) as i32 + start_ms_offset;
    HtsNote::new(
        symbols,
        sig.beat_per_bar,
        sig.beat_unit,
        bar,
        beat,
        key,
        time_axis.get_bpm_at_tick(note_start_tick),
        tone,
        is_slur,
        is_rest,
        if is_rest { "" } else { lang },
        "",
        start_ms as f64,
        end_ms as f64,
        note_start_tick,
        note_end_tick - note_start_tick,
    )
}

/// `HTSContextBuilder.FindFirstVowelIndex`.
pub fn find_first_vowel_index(symbols: &[String], is_vowel: impl Fn(&str) -> bool) -> usize {
    symbols.iter().position(|s| is_vowel(s)).unwrap_or(0)
}

/// `HTSContextBuilder.Stretch`: the start positions of `source` scaled by `ratio`, ending at `end_pos`.
pub fn stretch(source: &[f64], ratio: f64, end_pos: f64) -> Vec<f64> {
    let mut sum = end_pos - source.iter().sum::<f64>() * ratio;
    let mut result = Vec::with_capacity(source.len());
    result.push(sum);
    for &x in source {
        sum += x * ratio;
        result.push(sum);
    }
    result.pop();
    result
}

/// `HTSContextBuilder.AlignTimingPositions`: phoneme start positions (ms), each group of
/// durations stretched between two `(phoneme index, ms)` alignment points.
pub fn align_timing_positions(durations_ms: &[f64], align_points: &[(i32, f64)]) -> Vec<f64> {
    let mut positions = Vec::new();
    if durations_ms.is_empty() || align_points.is_empty() {
        return positions;
    }
    let first_count = (align_points[0].0 - 1).max(0) as usize;
    let initial: Vec<f64> = durations_ms.iter().take(first_count).copied().collect();
    positions.extend(stretch(&initial, 1.0, align_points[0].1));
    for pair in align_points.windows(2) {
        let (curr, next) = (pair[0], pair[1]);
        let count = next.0 - curr.0;
        if count <= 0 {
            continue;
        }
        let group: Vec<f64> = durations_ms.iter().skip(curr.0.max(0) as usize).take(count as usize).copied().collect();
        if group.is_empty() {
            continue;
        }
        let sum: f64 = group.iter().sum();
        let ratio = if sum == 0.0 { 0.0 } else { (next.1 - curr.1) / sum };
        positions.extend(stretch(&group, ratio, next.1));
    }
    positions
}

/// `HTSContextBuilder.BuildAlignedNoteTimingResult`: the phonemes `[start, end)` of a note with
/// their positions in ticks from the note; phoneme i starts at `positions_ms[i - 1]`.
pub fn build_aligned_note_timing_result(
    phonemes: &[String],
    start_index: i32,
    end_index: i32,
    positions_ms: &[f64],
    note_pos_ms: f64,
    ticks_between_ms_pos: impl Fn(f64, f64) -> i32,
) -> Vec<(String, i32)> {
    let mut result = Vec::new();
    for index in start_index..end_index {
        let Some(phoneme) = usize::try_from(index).ok().and_then(|i| phonemes.get(i)) else {
            continue;
        };
        if phoneme.is_empty() {
            continue;
        }
        let Some(&position) = usize::try_from(index - 1).ok().and_then(|i| positions_ms.get(i)) else {
            continue;
        };
        result.push((phoneme.clone(), ticks_between_ms_pos(note_pos_ms, position)));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_names_use_flats_and_octave_minus_one() {
        assert_eq!(tone_name(60), "C4");
        assert_eq!(tone_name(61), "Db4");
        assert_eq!(octave_num(61), "4");
        assert_eq!(tone_name(-1), "");
        assert_eq!(name_to_tone("Bb3"), 58);
        assert_eq!(name_to_tone("H4"), -1);
        assert_eq!(write_int(-2), "m2");
    }

    fn note(symbols: &[&str], tone: i32, start_ms: f64, end_ms: f64, ticks: i32, rest: bool) -> HtsNote {
        HtsNote::new(symbols.iter().map(|s| s.to_string()).collect(), 4, 4, 1, 0, 0, 120.0, tone, false, rest, if rest { "" } else { "JPN" }, "", start_ms, end_ms, ticks, 480)
    }

    fn kind(symbol: &str) -> &'static str {
        match symbol {
            "a" => "v",
            "pau" => "p",
            _ => "c",
        }
    }

    fn sentence() -> HtsSentence {
        let notes = vec![note(&["pau"], 0, 0.0, 2000.0, -1920, true), note(&["k", "a"], 60, 2000.0, 2500.0, 0, false), note(&["pau"], 0, 2500.0, 4500.0, 480, true)];
        let mut phonemes = Vec::new();
        for (i, n) in notes.iter().enumerate() {
            phonemes.extend(note_to_phonemes(i, &n.symbols, kind));
        }
        let mut sentence = HtsSentence::new(notes, phonemes);
        sentence.update_resolution(480);
        sentence.phrase.total_notes = 1;
        sentence.phrase.total_phonemes = 1;
        sentence.phrase.total_phrases = 1;
        for (i, n) in sentence.notes.iter_mut().enumerate() {
            n.index = i as i32;
            n.index_backwards = 2 - i as i32;
            n.sentence_dur_ms = 4500.0;
        }
        sentence.link_notes();
        sentence
    }

    #[test]
    fn consonants_count_the_distance_to_the_vowels() {
        let phonemes = note_to_phonemes(0, &["k".into(), "s".into(), "a".into(), "t".into()], kind);

        let distances: Vec<(i32, i32, i32, i32)> = phonemes.iter().map(|p| (p.position, p.position_backward, p.prev_vowel_distance, p.next_vowel_distance)).collect();
        assert_eq!(distances, vec![(1, 4, 0, 2), (2, 3, 0, 1), (3, 2, 0, 0), (4, 1, 1, 0)]);
    }

    #[test]
    fn note_lines_carry_phrase_and_note_contexts() {
        let line = sentence().dump(1);

        assert_eq!(
            line,
            "20000000 25000000 c@xx^pau-k+a=pau_xx%xx^xx_xx~xx-1!2[xx$1]xx\
             /A:xx-xx-xx@xx~xx/B:2_1_1@JPN|xx/C:xx+xx+xx@xx&xx\
             /D:xx!xx#xx$xx%xx|xx&xx;xx-xx\
             /E:C4]4^0=4/4~120!1@50#24+xx]2$2|20[20&24]24=50^50~1#1_200;250$96&24%xx[xx|0]0-n^xx+xx~xx=xx@xx$xx!xx%xx#xx|xx|xx-xx&xx&xx+xx[xx;xx]xx;xx~xx~xx^xx^xx@xx[xx#xx=xx!xx~xx+xx!xx^xx\
             /F:xx#xx#xx-xx$xx$xx+xx%xx;xx/G:xx_xx/H:3_4/I:xx_xx/J:1~1@1"
        );
    }

    #[test]
    fn rests_take_the_phrase_size_of_their_neighbours() {
        let sentence = sentence();

        assert!(sentence.dump(0).ends_with("/G:xx_xx/H:xx_xx/I:3_4/J:1~1@1"));
        assert!(sentence.dump(3).ends_with("/G:3_4/H:xx_xx/I:xx_xx/J:1~1@1"));
    }

    #[test]
    fn stretch_ends_at_the_alignment_point() {
        assert_eq!(stretch(&[10.0, 20.0], 2.0, 100.0), vec![40.0, 60.0]);
        assert!(stretch(&[], 1.0, 5.0).is_empty());
    }

    #[test]
    fn alignment_stretches_each_group_between_points() {
        let positions = align_timing_positions(&[100.0, 50.0, 50.0, 100.0], &[(1, 100.0), (3, 300.0), (4, 400.0)]);

        assert_eq!(positions, vec![100.0, 200.0, 300.0]);
    }

    #[test]
    fn aligned_results_skip_empty_and_unplaced_phonemes() {
        let phonemes: Vec<String> = ["pau", "k", "", "a"].iter().map(|s| s.to_string()).collect();

        let result = build_aligned_note_timing_result(&phonemes, 0, 5, &[90.0, 95.0, 100.0], 100.0, |a, b| (b - a) as i32);

        assert_eq!(result, vec![("k".to_string(), -10), ("a".to_string(), 0)]);
    }
}
