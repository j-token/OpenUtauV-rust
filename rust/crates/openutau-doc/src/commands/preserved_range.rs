//! Port of `Commands/PreservedRangeCommands.cs`.

use openutau_core::ustx::{PartId, UProject, UTickRange, ValidateOptions};

use super::voice_part_mut;
use crate::command::UCommand;

/// Replaces the part's preserved tick ranges, the region the DiffSinger take lock must not
/// re-sample. Renders read them from the part, so nothing else is rebuilt.
pub struct SetPreservedRangesCommand {
    pub part_id: PartId,
    before: Option<Vec<UTickRange>>,
    after: Option<Vec<UTickRange>>,
}

impl SetPreservedRangesCommand {
    pub fn new(project: &UProject, part_id: PartId, ranges: Option<Vec<UTickRange>>) -> Self {
        let before = project.part(part_id).and_then(|p| p.as_voice()).and_then(|p| p.preserved_ranges.clone());
        SetPreservedRangesCommand { part_id, before, after: Self::normalize(ranges) }
    }

    /// Drops empty ranges, sorts by start and merges touching or overlapping ones; `None` when
    /// nothing is left.
    pub fn normalize(ranges: Option<Vec<UTickRange>>) -> Option<Vec<UTickRange>> {
        let mut ranges: Vec<UTickRange> = ranges?.into_iter().filter(|r| r.end > r.start).collect();
        ranges.sort_by_key(|r| r.start);
        let mut merged: Vec<UTickRange> = Vec::new();
        for range in ranges {
            match merged.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => merged.push(range),
            }
        }
        (!merged.is_empty()).then_some(merged)
    }

    pub fn same_ranges(a: Option<&[UTickRange]>, b: Option<&[UTickRange]>) -> bool {
        a.unwrap_or_default() == b.unwrap_or_default()
    }

    fn apply(&self, project: &mut UProject, ranges: &Option<Vec<UTickRange>>) {
        if let Some(part) = voice_part_mut(project, self.part_id) {
            part.preserved_ranges = ranges.clone();
        }
    }
}

impl UCommand for SetPreservedRangesCommand {
    fn execute(&mut self, project: &mut UProject) {
        self.apply(project, &self.after);
    }
    fn unexecute(&mut self, project: &mut UProject) {
        self.apply(project, &self.before);
    }
    fn validate_options(&self) -> ValidateOptions {
        ValidateOptions { skip_timing: true, skip_phonemizer: true, part: Some(self.part_id), ..Default::default() }
    }
    fn part_id(&self) -> Option<PartId> {
        Some(self.part_id)
    }
    fn description(&self) -> String {
        "Set preserved ranges".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openutau_core::format::ustx;
    use openutau_core::ustx::{UPart, UVoicePart};

    fn r(start: i32, end: i32) -> UTickRange {
        UTickRange::new(start, end)
    }

    #[test]
    fn normalize_sorts_merges_and_drops_empty_ranges() {
        let normalized = SetPreservedRangesCommand::normalize(Some(vec![r(600, 900), r(0, 480), r(480, 500), r(700, 700), r(950, 940)]));
        assert_eq!(normalized, Some(vec![r(0, 500), r(600, 900)]));
        assert_eq!(SetPreservedRangesCommand::normalize(Some(vec![r(5, 5)])), None);
        assert_eq!(SetPreservedRangesCommand::normalize(None), None);
    }

    #[test]
    fn empty_and_missing_ranges_are_the_same() {
        assert!(SetPreservedRangesCommand::same_ranges(None, Some(&[])));
        assert!(!SetPreservedRangesCommand::same_ranges(Some(&[r(0, 1)]), None));
        assert!(SetPreservedRangesCommand::same_ranges(Some(&[r(0, 1)]), Some(&[r(0, 1)])));
    }

    #[test]
    fn execute_and_undo_swap_the_part_ranges() {
        let mut project = ustx::create();
        let part = UVoicePart { preserved_ranges: Some(vec![r(0, 10)]), ..Default::default() };
        let id = part.id;
        project.parts.push(UPart::Voice(part));
        let mut command = SetPreservedRangesCommand::new(&project, id, Some(vec![r(20, 30), r(25, 40)]));
        let ranges = |project: &UProject| project.part(id).unwrap().as_voice().unwrap().preserved_ranges.clone();

        command.execute(&mut project);
        assert_eq!(ranges(&project), Some(vec![r(20, 40)]));
        command.unexecute(&mut project);
        assert_eq!(ranges(&project), Some(vec![r(0, 10)]));
    }
}
