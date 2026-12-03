use serde::{Deserialize, Serialize};

/// A half-open tick range on a part's own timeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UTickRange {
    pub start: i32,
    pub end: i32,
}

impl UTickRange {
    pub fn new(start: i32, end: i32) -> Self {
        UTickRange { start, end }
    }

    pub fn overlaps(&self, range_start: i32, range_end: i32) -> bool {
        self.start < range_end && self.end > range_start
    }
}
