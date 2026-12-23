//! Telemetry engine.
//!
//! Collectors read sensors into [`Reading`]s; a worker thread polls them and
//! hands each result to a channel or a callback, so the UI never blocks on a
//! sensor read. [`History`] keeps a bounded record of every metric.

mod cpu;
mod demo;
mod device;
mod gpu;
mod history;
mod hwmon;
mod memory;
mod reading;
mod root;
mod system;
#[cfg(test)]
mod tests;
mod thermal;

pub use demo::DemoCollector;
pub use history::{CAPACITY, HISTORY_SPAN, History, MAX_METRICS, Point, SAMPLE_INTERVAL, Series};
pub use reading::{Device, Kind, Reading, State};
pub use root::SysRoot;
pub use system::SystemCollector;

use crossbeam_channel::{SendTimeoutError, Sender};
use model::CancelToken;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Telemetry engine errors.
#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    #[error("failed to read sensor {sensor}: {source}")]
    Read {
        sensor: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid value from sensor {sensor}: {detail}")]
    InvalidValue { sensor: String, detail: String },
    #[error("sensor unavailable: {0}")]
    Unavailable(String),
    #[error("failed to spawn the thread for collector {collector}")]
    Spawn {
        collector: String,
        #[source]
        source: std::io::Error,
    },
}

/// Sample collector for a group of sensors.
pub trait Collector: Send + 'static {
    /// Stable name (used for the thread name and in logs).
    fn name(&self) -> &str;

    /// Reads the sensors once. Must be fast and must not block for long.
    fn poll(&mut self) -> Result<Vec<Reading>, TelemetryError>;
}

/// Message sent by the telemetry worker.
#[derive(Debug)]
pub enum TelemetryEvent {
    /// Every sensor present in one cycle.
    Samples(Vec<Reading>),
    /// Read failure; the worker keeps trying on the next cycle.
    Error {
        collector: String,
        error: TelemetryError,
    },
}

/// Handle to a running telemetry worker.
///
/// # Shutdown
///
/// Shutdown has two phases: [`cancel`](Self::cancel) only signals and returns
/// immediately; [`join`](Self::join) waits for the thread, which can take as
/// long as an in-flight `poll` (or up to ~50 ms with a full channel).
///
/// Recommended order for the UI (e.g. when closing the window, stage 3):
///
/// 1. cancel **all** workers first ([`shutdown_all`] does steps 1 and 3);
/// 2. optionally drop the channel receiver;
/// 3. only then `join` each handle.
///
/// This way the waits overlap and the total time is that of the slowest
/// `poll`, not their sum. Calling `stop()`/drop sequentially, one handle at a
/// time, adds the waits up. To avoid blocking the render loop, the UI can
/// cancel and poll [`is_finished`](Self::is_finished) every frame before `join`.
///
/// `Drop` cancels and joins as a safety net.
#[derive(Debug)]
pub struct WorkerHandle {
    cancel: CancelToken,
    thread: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Phase 1: signals cancellation without blocking.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    /// `true` if the thread has already finished (`join` will not block).
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Phase 2: waits for the thread to finish. Also cancels, for safety,
    /// so it never waits on a worker that was not signalled.
    pub fn join(mut self) {
        self.shutdown();
    }

    /// Cancels and lets the thread end by itself, for a `poll` that is stuck
    /// in the kernel and would hang [`join`](Self::join).
    pub fn detach(mut self) {
        self.cancel.cancel();
        self.thread = None;
    }

    /// Cancels and waits (both phases for a single worker).
    pub fn stop(self) {
        self.join();
    }

    fn shutdown(&mut self) {
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() {
            // A panic in the collector is already isolated in its thread; nothing to propagate.
            let _ = thread.join();
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Shuts down several workers in two phases: cancels all of them and only
/// then joins each one, overlapping the waits.
pub fn shutdown_all(handles: impl IntoIterator<Item = WorkerHandle>) {
    let handles: Vec<WorkerHandle> = handles.into_iter().collect();
    for handle in &handles {
        handle.cancel();
    }
    for handle in handles {
        handle.join();
    }
}

/// Maximum wait for channel space before re-checking cancellation. Bounds
/// `stop()` latency when the channel is full.
const SEND_SLICE: Duration = Duration::from_millis(50);

/// Sends `event`, waiting for channel space in [`SEND_SLICE`] slices and
/// re-checking cancellation between them.
///
/// With a full channel and a live receiver (slow UI), the worker applies
/// backpressure instead of dropping data: no sample or error is lost, and
/// cancellation is still honoured within `SEND_SLICE`. A plain blocking `send`
/// would ignore cancellation and hang `join`.
///
/// Returns `false` if the worker must exit (cancelled or no receiver).
fn send_cancellable(
    tx: &Sender<TelemetryEvent>,
    mut event: TelemetryEvent,
    cancel: &CancelToken,
) -> bool {
    loop {
        if cancel.is_cancelled() {
            return false;
        }
        match tx.send_timeout(event, SEND_SLICE) {
            Ok(()) => return true,
            Err(SendTimeoutError::Timeout(back)) => event = back,
            Err(SendTimeoutError::Disconnected(_)) => return false,
        }
    }
}

/// Starts `collector` on a dedicated thread, calling `poll` every `interval`
/// until cancelled or until the channel receiver is dropped.
pub fn spawn_collector<C: Collector>(
    collector: C,
    interval: Duration,
    tx: Sender<TelemetryEvent>,
) -> Result<WorkerHandle, TelemetryError> {
    spawn_with(collector, interval, move |event, cancel| {
        send_cancellable(&tx, event, cancel)
    })
}

/// Like [`spawn_collector`], handing each event to `sink` on the worker thread.
/// Nothing queues up while the reader is idle.
pub fn spawn_sink<C: Collector>(
    collector: C,
    interval: Duration,
    mut sink: impl FnMut(TelemetryEvent) + Send + 'static,
) -> Result<WorkerHandle, TelemetryError> {
    spawn_with(collector, interval, move |event, _| {
        sink(event);
        true
    })
}

fn spawn_with<C: Collector>(
    mut collector: C,
    interval: Duration,
    mut deliver: impl FnMut(TelemetryEvent, &CancelToken) -> bool + Send + 'static,
) -> Result<WorkerHandle, TelemetryError> {
    let cancel = CancelToken::new();
    let worker_cancel = cancel.clone();
    let name = collector.name().to_owned();
    let thread = thread::Builder::new()
        .name(format!("telemetry-{name}"))
        .spawn(move || {
            while !worker_cancel.is_cancelled() {
                let event = match collector.poll() {
                    Ok(samples) => TelemetryEvent::Samples(samples),
                    Err(error) => TelemetryEvent::Error {
                        collector: collector.name().to_owned(),
                        error,
                    },
                };
                if !deliver(event, &worker_cancel) || worker_cancel.wait_timeout(interval) {
                    break;
                }
            }
        })
        .map_err(|source| TelemetryError::Spawn {
            collector: name,
            source,
        })?;
    Ok(WorkerHandle {
        cancel,
        thread: Some(thread),
    })
}

#[cfg(test)]
mod worker_tests {
    use super::*;
    use model::{DataSource, MetricId, SensorOrigin};
    use std::time::Instant;

    struct Fake {
        n: u32,
    }

    impl Collector for Fake {
        fn name(&self) -> &str {
            "fake"
        }

        fn poll(&mut self) -> Result<Vec<Reading>, TelemetryError> {
            self.n += 1;
            if self.n.is_multiple_of(2) {
                return Err(TelemetryError::Unavailable("even".into()));
            }
            Ok(vec![Reading {
                id: MetricId::new("fake"),
                device: Device {
                    key: "fake".into(),
                    title: "Fake".into(),
                },
                label: "Fake".into(),
                kind: Kind::Usage,
                state: State::Value(f64::from(self.n)),
                origin: SensorOrigin {
                    source: DataSource::mock(),
                    chip: None,
                    label: None,
                },
            }])
        }
    }

    #[test]
    fn worker_delivers_samples_and_errors_then_stops() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let handle = spawn_collector(Fake { n: 0 }, Duration::from_millis(1), tx).unwrap();
        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(first, TelemetryEvent::Samples(ref s) if s.len() == 1));
        let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(second, TelemetryEvent::Error { .. }));

        let start = Instant::now();
        handle.stop();
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn worker_exits_when_receiver_dropped() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        drop(rx);
        let handle = spawn_collector(Fake { n: 0 }, Duration::from_secs(60), tx).unwrap();
        // No receiver: the thread exits on its own; stop() must not hang.
        handle.stop();
    }

    /// Runs `f` on another thread and fails if it does not finish within
    /// `limit`, so a deadlock regression fails instead of hanging CI.
    fn within<F: FnOnce() + Send + 'static>(limit: Duration, f: F) {
        let (done_tx, done_rx) = crossbeam_channel::bounded(1);
        thread::spawn(move || {
            f();
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(limit)
            .expect("operation did not finish within the time limit");
    }

    #[test]
    fn stop_returns_with_full_bounded_channel() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let handle = spawn_collector(Fake { n: 0 }, Duration::from_millis(1), tx).unwrap();
        // Wait for the channel to fill up; the receiver stays alive and nobody reads.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !rx.is_full() {
            assert!(Instant::now() < deadline, "channel did not fill up");
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(20)); // worker is blocked on send
        within(Duration::from_secs(5), move || handle.stop());
        drop(rx);
    }

    /// Collector whose `poll` is slow, simulating a slow sensor read.
    struct Slow;

    impl Collector for Slow {
        fn name(&self) -> &str {
            "slow"
        }

        fn poll(&mut self) -> Result<Vec<Reading>, TelemetryError> {
            thread::sleep(Duration::from_millis(200));
            Ok(Vec::new())
        }
    }

    #[test]
    fn cancel_is_non_blocking_and_join_finishes() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let handle = spawn_collector(Slow, Duration::from_secs(60), tx).unwrap();
        thread::sleep(Duration::from_millis(20)); // inside the slow poll
        let start = Instant::now();
        handle.cancel();
        assert!(start.elapsed() < Duration::from_millis(100));
        assert!(handle.cancel_token().is_cancelled());
        within(Duration::from_secs(5), move || handle.join());
    }

    #[test]
    fn shutdown_all_cancels_every_worker_before_joining() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let handles: Vec<WorkerHandle> = (0..4)
            .map(|_| spawn_collector(Slow, Duration::from_secs(60), tx.clone()).unwrap())
            .collect();
        let tokens: Vec<CancelToken> = handles.iter().map(|h| h.cancel_token().clone()).collect();
        thread::sleep(Duration::from_millis(20));
        within(Duration::from_secs(5), move || shutdown_all(handles));
        assert!(tokens.iter().all(CancelToken::is_cancelled));
    }
}
