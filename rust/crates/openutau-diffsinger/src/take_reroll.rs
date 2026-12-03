//! Port of `DiffSinger/DiffSingerTakeReroll.cs`: one-shot "re-sample this tick range" requests.
//! The piano roll records them; the renderer consumes them when it names its cache file, so the
//! audio cache cannot hand back the previous take.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use once_cell::sync::Lazy;
use parking_lot::Mutex;

const REQUEST_TTL: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq)]
struct RerollRequest {
    track_no: usize,
    start_tick: i32,
    end_tick: i32,
    nonce: i32,
    created: SystemTime,
}

/// What a render took over: the nonce for the cache name (0 when nothing was requested), the
/// requested ranges clipped to the phrase, and what `restore` needs to put them back.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsumedReroll {
    pub nonce: i32,
    pub ranges: Option<Vec<(i32, i32)>>,
    pub created: SystemTime,
    pub epoch: i32,
}

#[derive(Default)]
pub struct RerollQueue {
    requests: Vec<RerollRequest>,
    /// Bumped on every consume per track, so a restore from an older render cycle cannot
    /// resurrect a request a newer render already took over.
    track_epoch: HashMap<usize, i32>,
    next_nonce: i32,
}

impl RerollQueue {
    fn purge(&mut self, now: SystemTime) {
        self.requests.retain(|r| now.duration_since(r.created).map_or(true, |age| age <= REQUEST_TTL));
    }

    pub fn request(&mut self, track_no: usize, ranges: &[(i32, i32)], now: SystemTime) {
        self.purge(now);
        self.next_nonce += 1;
        let nonce = self.next_nonce;
        for &(start, end) in ranges.iter().filter(|(start, end)| end > start) {
            self.requests.push(RerollRequest { track_no, start_tick: start, end_tick: end, nonce, created: now });
        }
    }

    /// Takes this phrase's slice of every overlapping request; the remainders stay for other
    /// phrases covered by the same request.
    pub fn consume(&mut self, track_no: usize, phrase_start_tick: i32, phrase_end_tick: i32, now: SystemTime) -> ConsumedReroll {
        self.purge(now);
        let epoch = self.track_epoch.get(&track_no).map_or(1, |e| e + 1);
        self.track_epoch.insert(track_no, epoch);
        let mut consumed = ConsumedReroll { nonce: 0, ranges: None, created: now, epoch };
        let mut i = self.requests.len();
        while i > 0 {
            i -= 1;
            let request = self.requests[i].clone();
            if request.track_no != track_no || request.end_tick <= phrase_start_tick || request.start_tick >= phrase_end_tick {
                continue;
            }
            let start = request.start_tick.max(phrase_start_tick);
            let end = request.end_tick.min(phrase_end_tick);
            if end <= start {
                continue;
            }
            consumed.ranges.get_or_insert_with(Vec::new).push((start, end));
            consumed.nonce = consumed.nonce.max(request.nonce);
            if request.created < consumed.created {
                consumed.created = request.created;
            }
            self.requests.remove(i);
            if request.start_tick < start {
                self.requests.push(RerollRequest { end_tick: start, ..request.clone() });
            }
            if request.end_tick > end {
                self.requests.push(RerollRequest { start_tick: end, ..request });
            }
        }
        consumed
    }

    /// Puts a consumed request back when its render was cancelled or failed, unless a newer
    /// render cycle of the track already took over.
    pub fn restore(&mut self, track_no: usize, consumed: &ConsumedReroll, now: SystemTime) {
        let Some(ranges) = consumed.ranges.as_ref().filter(|_| consumed.nonce != 0) else {
            return;
        };
        if self.track_epoch.get(&track_no) != Some(&consumed.epoch) {
            return;
        }
        self.purge(now);
        for &(start, end) in ranges.iter().filter(|(start, end)| end > start) {
            self.requests.push(RerollRequest {
                track_no,
                start_tick: start,
                end_tick: end,
                nonce: consumed.nonce,
                created: consumed.created,
            });
        }
    }

    pub fn clear(&mut self) {
        self.requests.clear();
        self.track_epoch.clear();
    }
}

static QUEUE: Lazy<Mutex<RerollQueue>> = Lazy::new(Default::default);

pub fn request(track_no: usize, ranges: &[(i32, i32)]) {
    QUEUE.lock().request(track_no, ranges, SystemTime::now());
}

pub fn consume(track_no: usize, phrase_start_tick: i32, phrase_end_tick: i32) -> ConsumedReroll {
    QUEUE.lock().consume(track_no, phrase_start_tick, phrase_end_tick, SystemTime::now())
}

pub fn restore(track_no: usize, consumed: &ConsumedReroll) {
    QUEUE.lock().restore(track_no, consumed, SystemTime::now());
}

pub fn clear() {
    QUEUE.lock().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_consumed_once_per_overlapping_phrase() {
        let now = SystemTime::now();
        let mut queue = RerollQueue::default();
        queue.request(0, &[(100, 500), (700, 700)], now);

        let first = queue.consume(0, 0, 300, now);
        assert_eq!(first.nonce, 1);
        assert_eq!(first.ranges, Some(vec![(100, 300)]));
        assert_eq!(queue.consume(0, 0, 300, now).nonce, 0);
        assert_eq!(queue.consume(1, 300, 600, now).nonce, 0);
        let second = queue.consume(0, 300, 600, now);
        assert_eq!(second.ranges, Some(vec![(300, 500)]));
        assert_eq!(queue.consume(0, 0, 1000, now).ranges, None);
    }

    #[test]
    fn restore_returns_the_request_unless_a_newer_render_took_over() {
        let now = SystemTime::now();
        let mut queue = RerollQueue::default();
        queue.request(0, &[(0, 100)], now);
        let taken = queue.consume(0, 0, 100, now);

        queue.restore(0, &taken, now);
        let again = queue.consume(0, 0, 100, now);
        assert_eq!(again.ranges, Some(vec![(0, 100)]));

        let _newer = queue.consume(0, 0, 100, now);
        queue.restore(0, &again, now);
        assert_eq!(queue.consume(0, 0, 100, now).nonce, 0);
    }

    #[test]
    fn old_requests_expire() {
        let then = SystemTime::now();
        let mut queue = RerollQueue::default();
        queue.request(0, &[(0, 100)], then);

        assert_eq!(queue.consume(0, 0, 100, then + Duration::from_secs(121)).nonce, 0);
    }
}
