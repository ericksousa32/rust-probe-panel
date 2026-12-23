//! Fixed-size history of every metric.
//!
//! Stage 3 asks for windows of 1 s, 5 s and 15 min. They are read here as time
//! spans over one history sampled every second: the live value (1 s), a short
//! span for smoothing and spike detection (5 s) and the longest span kept for
//! charts (15 min). [`Series::window`] returns any of them.

use crate::reading::{Device, Kind, Reading, State};
use model::{MetricId, SensorOrigin};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

/// Default interval between samples.
pub const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
/// Longest window kept.
pub const HISTORY_SPAN: Duration = Duration::from_secs(15 * 60);
/// Both ends of [`HISTORY_SPAN`] at [`SAMPLE_INTERVAL`].
pub const CAPACITY: usize = 901;
/// Far above real machines (two per CPU plus a few dozen sensors); bounds the
/// history to about 10.6 MiB (24-byte points).
pub const MAX_METRICS: usize = 512;

/// One measured value. Gaps in time mean the sensor gave none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Time since the history started.
    pub at: Duration,
    pub value: f64,
}

/// Everything known about one metric.
#[derive(Debug)]
pub struct Series {
    pub id: MetricId,
    pub device: Device,
    pub label: String,
    pub kind: Kind,
    pub origin: SensorOrigin,
    /// `None` while the sensor is not there.
    pub state: Option<State>,
    /// Lowest and highest value of the session.
    pub range: Option<(f64, f64)>,
    points: VecDeque<Point>,
    seen: Duration,
}

impl Series {
    fn new(reading: Reading, at: Duration, capacity: usize) -> Self {
        let mut series = Self {
            id: reading.id,
            device: reading.device,
            label: reading.label,
            kind: reading.kind,
            origin: reading.origin,
            state: None,
            range: None,
            points: VecDeque::with_capacity(capacity),
            seen: at,
        };
        series.push(reading.state, at, capacity);
        series
    }

    fn push(&mut self, state: State, at: Duration, capacity: usize) {
        self.state = Some(state);
        self.seen = at;
        if let State::Value(value) = state {
            if self.points.len() >= capacity {
                self.points.pop_front();
            }
            self.points.push_back(Point { at, value });
            let (low, high) = self.range.unwrap_or((value, value));
            self.range = Some((low.min(value), high.max(value)));
        }
    }

    #[cfg(test)]
    pub(crate) fn allocated(&self) -> usize {
        self.points.capacity()
    }

    /// Points of the last `span` before `now`, oldest first.
    pub fn window(&self, now: Duration, span: Duration) -> impl Iterator<Item = &Point> {
        let from = now.saturating_sub(span);
        self.points.iter().filter(move |p| p.at >= from)
    }
}

/// Histories in the order the metrics first appeared.
#[derive(Debug)]
pub struct History {
    series: Vec<Series>,
    index: HashMap<MetricId, usize>,
    capacity: usize,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::with_limits(CAPACITY, MAX_METRICS)
    }
}

impl History {
    pub fn with_limits(capacity: usize, limit: usize) -> Self {
        Self {
            series: Vec::new(),
            index: HashMap::new(),
            capacity: capacity.max(1),
            limit,
        }
    }

    pub fn series(&self) -> &[Series] {
        &self.series
    }

    /// Records one complete collection; a metric missing from it is gone.
    pub fn record(&mut self, readings: Vec<Reading>, at: Duration) {
        for series in &mut self.series {
            series.state = None;
        }
        let mut new = Vec::new();
        for reading in readings {
            match self.index.get(&reading.id) {
                Some(&i) => {
                    let series = &mut self.series[i];
                    series.push(reading.state, at, self.capacity);
                    series.device = reading.device;
                    series.label = reading.label;
                    series.origin = reading.origin;
                }
                None => new.push(reading),
            }
        }
        // After the known ones, so only metrics that are really gone make room.
        for reading in new {
            if self.index.contains_key(&reading.id) {
                continue;
            }
            if self.series.len() >= self.limit && !self.evict_gone() {
                break;
            }
            self.index.insert(reading.id.clone(), self.series.len());
            self.series.push(Series::new(reading, at, self.capacity));
        }
    }

    /// Drops the metric that has been gone the longest.
    fn evict_gone(&mut self) -> bool {
        let gone = self
            .series
            .iter()
            .enumerate()
            .filter(|(_, s)| s.state.is_none())
            .min_by_key(|(_, s)| s.seen)
            .map(|(i, _)| i);
        let Some(gone) = gone else {
            return false;
        };
        self.series.remove(gone);
        self.index = self
            .series
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), i))
            .collect();
        true
    }
}
