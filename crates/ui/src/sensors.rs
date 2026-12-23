//! The Sensors screen and the worker that feeds it.

use crate::filter::{self, Query};
use crate::nav::Section;
use crate::sheet::{Entry, RESTRICTED, source_label};
use eframe::egui::{self, RichText};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use telemetry::{
    Collector, Device, History, Kind, SAMPLE_INTERVAL, State, TelemetryEvent, WorkerHandle,
    spawn_sink,
};

/// Without a sample for this long, shown values are no longer current.
const STALE_AFTER: Duration = SAMPLE_INTERVAL.saturating_mul(3);
/// Narrowest useful column for a sensor's source.
const SOURCE_WIDTH: f32 = 220.0;
/// How long closing waits for a read in progress.
const CLOSE_WAIT: Duration = Duration::from_millis(200);

/// Written by the worker, read by the UI.
#[derive(Default)]
struct Shared {
    history: History,
    /// Events received, to know when to copy the rows again.
    events: u64,
    failed: bool,
    /// Both clocks: the monotonic one stops during suspend.
    updated: Option<(Instant, SystemTime)>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Snapshot of one sensor, so nothing is locked while drawing.
#[derive(Debug, Clone)]
struct Row {
    device: Device,
    label: String,
    kind: Kind,
    state: Option<State>,
    range: Option<(f64, f64)>,
    source: String,
}

impl Row {
    fn key(&self) -> String {
        format!("{} · {}", self.device.title, self.label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Loading,
    Live,
    NoSensors,
    Stale,
    Failed,
}

pub struct Monitor {
    shared: Arc<Mutex<Shared>>,
    /// `None` if the thread could not start.
    handle: Option<WorkerHandle>,
    /// Samples only repaint the window while the screen is shown.
    watching: Arc<AtomicBool>,
    seen: u64,
    rows: Vec<Row>,
}

impl Monitor {
    pub fn start(collector: impl Collector, wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let watching = Arc::new(AtomicBool::new(false));
        let (worker, watched) = (Arc::clone(&shared), Arc::clone(&watching));
        let started = Instant::now();
        let handle = spawn_sink(collector, SAMPLE_INTERVAL, move |event| {
            let mut shared = lock(&worker);
            let first = shared.events == 0;
            shared.events += 1;
            match event {
                TelemetryEvent::Samples(readings) => {
                    shared.history.record(readings, started.elapsed());
                    shared.updated = Some((Instant::now(), SystemTime::now()));
                    shared.failed = false;
                }
                TelemetryEvent::Error { .. } => shared.failed = true,
            }
            drop(shared);
            if first || watched.load(Ordering::Relaxed) {
                wake();
            }
        })
        .ok();
        Self {
            shared,
            handle,
            watching,
            seen: 0,
            rows: Vec::new(),
        }
    }

    /// Asks the worker to end without waiting for it.
    pub fn cancel(&self) {
        if let Some(handle) = &self.handle {
            handle.cancel();
        }
    }

    pub fn watch(&self, watching: bool) {
        self.watching.store(watching, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn is_watching(&self) -> bool {
        self.watching.load(Ordering::Relaxed)
    }

    /// Copies new samples. `true` when the list of sensors changed.
    pub fn refresh(&mut self) -> bool {
        let shared = lock(&self.shared);
        if shared.events == self.seen {
            return false;
        }
        self.seen = shared.events;
        let rows: Vec<Row> = shared
            .history
            .series()
            .iter()
            .map(|s| Row {
                device: s.device.clone(),
                label: s.label.clone(),
                kind: s.kind,
                state: s.state,
                range: s.range,
                source: s
                    .origin
                    .source
                    .locator
                    .clone()
                    .unwrap_or_else(|| source_label(&s.origin.source)),
            })
            .collect();
        drop(shared);
        let changed = !rows.iter().map(Row::key).eq(self.rows.iter().map(Row::key));
        self.rows = rows;
        changed
    }

    /// Search entries, one per sensor.
    pub fn entries(&self) -> impl Iterator<Item = Entry> {
        self.rows.iter().map(|row| Entry {
            section: Section::Sensors,
            id: None,
            key: row.key(),
            value: row.kind.name().to_owned(),
            source: Some(row.source.clone()),
        })
    }

    pub fn status(&self) -> Status {
        let shared = lock(&self.shared);
        let ended = self.handle.as_ref().is_none_or(WorkerHandle::is_finished);
        if ended || shared.failed {
            return Status::Failed;
        }
        match shared.updated {
            None => Status::Loading,
            Some((monotonic, wall))
                if monotonic.elapsed() > STALE_AFTER
                    || wall.elapsed().is_ok_and(|age| age > STALE_AFTER) =>
            {
                Status::Stale
            }
            Some(_) if shared.history.series().is_empty() => Status::NoSensors,
            Some(_) => Status::Live,
        }
    }

    pub fn show(&self, ui: &mut egui::Ui, query: &Query, entries: &[Entry]) {
        // Noticing that samples stopped needs a frame nobody else asks for.
        ui.ctx().request_repaint_after(STALE_AFTER);
        let status = self.status();
        match status {
            Status::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading sensors…");
                });
                return;
            }
            Status::NoSensors => {
                ui.label("No sensors found on this system.");
                return;
            }
            Status::Failed => {
                ui.label("Sensors could not be read.");
            }
            Status::Stale => {
                ui.label("Sensor readings are not updating.");
            }
            Status::Live => {}
        }
        if status == Status::Live && self.lacks_board_sensors() {
            ui.weak("This system exposes no motherboard fan or voltage sensors.");
        }
        let matching: HashSet<&str> = filter::visible_entries(query, Section::Sensors, entries)
            .into_iter()
            .filter(|e| query.matches_entry(e))
            .map(|e| e.key.as_str())
            .collect();
        // A search for the screen itself ("sensors") matches no row: show all.
        let shown: Vec<&Row> = self
            .rows
            .iter()
            .filter(|r| matching.is_empty() || matching.contains(r.key().as_str()))
            .collect();
        let mut devices: Vec<&Device> = Vec::new();
        for row in &shown {
            if !devices.iter().any(|d| d.key == row.device.key) {
                devices.push(&row.device);
            }
        }
        let column = (ui.available_width() / 6.0).max(80.0);
        // What the other columns leave; a narrow window scrolls sideways.
        let source_width = (ui.available_width() - column * 4.6).max(SOURCE_WIDTH);
        for device in devices {
            egui::CollapsingHeader::new(&device.title)
                .id_salt(&device.key)
                .default_open(true)
                .show(ui, |ui| {
                    egui::Grid::new(("sensors", &device.key))
                        .num_columns(5)
                        .striped(true)
                        .min_col_width(column)
                        .max_col_width(source_width.max(column * 1.6))
                        .show(ui, |ui| {
                            for title in ["Sensor", "Current", "Minimum", "Maximum"] {
                                ui.label(RichText::new(title).strong());
                            }
                            source_cell(ui, source_width, RichText::new("Source").strong());
                            ui.end_row();
                            for row in shown.iter().filter(|r| r.device.key == device.key) {
                                let current = matches!(status, Status::Live);
                                ui.label(&row.label);
                                ui.label(current_text(row, current));
                                let (low, high) = row.range.map_or_else(
                                    || ("—".to_owned(), "—".to_owned()),
                                    |(l, h)| (format_value(row.kind, l), format_value(row.kind, h)),
                                );
                                ui.label(low);
                                ui.label(high);
                                let source = RichText::new(&row.source).weak();
                                source_cell(ui, source_width, source);
                                ui.end_row();
                            }
                        });
                });
        }
    }

    /// Whether the motherboard reports no fan or voltage.
    fn lacks_board_sensors(&self) -> bool {
        !self
            .rows
            .iter()
            .any(|r| matches!(r.kind, Kind::Fan | Kind::Voltage) && on_board(&r.device))
    }
}

/// Graphics cards, batteries, chargers and USB devices have fans and voltages
/// of their own.
fn on_board(device: &Device) -> bool {
    !["|amdgpu", "|nouveau", "|i915", "|xe"]
        .iter()
        .any(|gpu| device.key.ends_with(gpu))
        && !["/power_supply/", "/usb"]
            .iter()
            .any(|bus| device.key.contains(bus))
}

impl Drop for Monitor {
    /// A read stuck in the kernel must not keep the window from closing.
    fn drop(&mut self) {
        let Some(handle) = self.handle.take() else {
            return;
        };
        handle.cancel();
        let deadline = Instant::now() + CLOSE_WAIT;
        while !handle.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        if handle.is_finished() {
            handle.join();
        } else {
            handle.detach();
        }
    }
}

/// A cell of exactly `width`: text that does not fit is cut with "…", and
/// hovering shows all of it.
fn source_cell(ui: &mut egui::Ui, width: f32, text: RichText) {
    ui.scope(|ui| {
        ui.set_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}

fn current_text(row: &Row, live: bool) -> String {
    match row.state {
        None => "Not present",
        // An old number must not pass for the current one.
        Some(_) if !live => "Not updating",
        Some(State::Value(value)) => return format_value(row.kind, value),
        Some(State::Pending) => "Waiting…",
        Some(State::Restricted) => RESTRICTED,
        Some(State::Failed) => "Read failed",
        Some(State::Invalid) => "Invalid reading",
        Some(State::Asleep) => "Device asleep",
    }
    .to_owned()
}

fn format_value(kind: Kind, value: f64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    let unit = kind.unit();
    let symbol = unit.symbol();
    match kind {
        Kind::Memory if value >= GIB => format!("{:.2} GiB", value / GIB),
        Kind::Memory => format!("{:.0} MiB", value / f64::from(1 << 20)),
        Kind::Voltage => format!("{value:.3} {symbol}"),
        Kind::Current => format!("{value:.2} {symbol}"),
        Kind::Temperature | Kind::Power => format!("{value:.1} {symbol}"),
        Kind::Fan | Kind::Frequency | Kind::Usage => format!("{value:.0} {symbol}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use telemetry::{DemoCollector, Reading, TelemetryError};

    fn wait(monitor: &mut Monitor, status: Status) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while monitor.status() != status {
            assert!(Instant::now() < deadline, "never {status:?}");
            thread::sleep(Duration::from_millis(5));
        }
        monitor.refresh();
    }

    /// All the text drawn by the screen for `search`.
    fn draw(monitor: &Monitor, search: &str) -> String {
        let texts = draw_at(monitor, search, 1200.0);
        texts.into_iter().map(|(text, _)| text + "\n").collect()
    }

    /// Each text with the number of lines it takes in a window `width` wide.
    fn draw_at(monitor: &Monitor, search: &str, width: f32) -> Vec<(String, usize)> {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, usize)>) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), t.galley.rows.len()));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let entries: Vec<Entry> = monitor.entries().collect();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 2000.0),
            )),
            ..Default::default()
        };
        let mut text = Vec::new();
        // The first frame only measures the grids.
        for _ in 0..3 {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                monitor.show(ui, &Query::new(search), &entries);
            });
            output.textures_delta.clear();
            text.clear();
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut text);
            }
        }
        text
    }

    struct Fixed(Vec<Result<Vec<Reading>, ()>>);

    impl Collector for Fixed {
        fn name(&self) -> &str {
            "fixed"
        }

        fn poll(&mut self) -> Result<Vec<Reading>, TelemetryError> {
            self.0[0]
                .clone()
                .map_err(|()| TelemetryError::Unavailable("fixture".into()))
        }
    }

    #[test]
    fn demo_sensors_are_grouped_searchable_and_labelled() {
        let mut monitor = Monitor::start(DemoCollector::default(), || {});
        wait(&mut monitor, Status::Live);
        let all = draw(&monitor, "");
        for text in [
            "Demo CPU",
            "Demo board",
            "CPU fan",
            "Minimum",
            "RPM",
            "SAMPLE (mock)",
        ] {
            assert!(all.contains(text), "{text} missing in {all}");
        }
        let fans = draw(&monitor, "fan");
        assert!(fans.contains("CPU fan") && !fans.contains("Edge temperature"));
        assert!(draw(&monitor, "sensors").contains("Edge temperature"));
    }

    #[test]
    fn empty_failed_and_stale_states() {
        let mut empty = Monitor::start(Fixed(vec![Ok(Vec::new())]), || {});
        wait(&mut empty, Status::NoSensors);
        assert!(draw(&empty, "").contains("No sensors found"));
        let mut failed = Monitor::start(Fixed(vec![Err(())]), || {});
        wait(&mut failed, Status::Failed);
        assert!(draw(&failed, "").contains("Sensors could not be read."));

        let mut monitor = Monitor::start(DemoCollector::default(), || {});
        wait(&mut monitor, Status::Live);
        monitor.cancel();
        let old = Instant::now();
        while !monitor.handle.as_ref().unwrap().is_finished() {
            assert!(old.elapsed() < Duration::from_secs(5));
        }
        lock(&monitor.shared).updated = Some((old, SystemTime::UNIX_EPOCH));
        // A dead worker is a failure; its last values are not shown as current.
        assert_eq!(monitor.status(), Status::Failed);
        let text = draw(&monitor, "");
        assert!(text.contains("Not updating") && text.contains("Demo board"));
    }

    #[test]
    fn a_narrow_window_keeps_headers_and_sources_on_one_line() {
        let path = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq";
        let reading = Reading {
            id: model::MetricId::new("a"),
            device: Device {
                key: "cpu".into(),
                title: "CPU".into(),
            },
            label: "CPU 0 frequency".into(),
            kind: Kind::Frequency,
            state: State::Value(1200.0),
            origin: model::SensorOrigin {
                source: model::DataSource::new(model::SourceKind::Sysfs, path),
                chip: None,
                label: None,
            },
        };
        let mut monitor = Monitor::start(Fixed(vec![Ok(vec![reading])]), || {});
        wait(&mut monitor, Status::Live);
        // The main area of a 640 px window.
        let texts = draw_at(&monitor, "", 400.0);
        for wanted in ["Source", path] {
            let found = texts.iter().find(|(text, _)| text == wanted);
            assert_eq!(found.map(|f| f.1), Some(1), "{wanted} in {texts:?}");
        }
    }

    #[test]
    fn only_motherboard_fans_and_voltages_silence_the_notice() {
        let reading = |key: &str| Reading {
            id: model::MetricId::new(key),
            device: Device {
                key: key.into(),
                title: key.into(),
            },
            label: "in0".into(),
            kind: Kind::Voltage,
            state: State::Value(12.0),
            origin: model::SensorOrigin {
                source: model::DataSource::mock(),
                chip: None,
                label: None,
            },
        };
        let lacks = |key: &str| {
            let mut monitor = Monitor::start(Fixed(vec![Ok(vec![reading(key)])]), || {});
            wait(&mut monitor, Status::Live);
            draw(&monitor, "").contains("no motherboard fan or voltage")
        };
        for elsewhere in [
            "sys/devices/pci/0000:03:00.0|amdgpu",
            "sys/devices/LNXSYSTM:00/PNP0C0A:00/power_supply/BAT0|BAT0",
            "sys/devices/pci/0000:00:14.0/usb1/1-2|corsairpsu",
        ] {
            assert!(lacks(elsewhere), "{elsewhere}");
        }
        assert!(!lacks("sys/devices/platform/nct6775.656|nct6798"));
    }

    #[test]
    fn closing_does_not_wait_for_a_stuck_read() {
        struct Stuck;
        impl Collector for Stuck {
            fn name(&self) -> &str {
                "stuck"
            }
            fn poll(&mut self) -> Result<Vec<Reading>, TelemetryError> {
                thread::sleep(Duration::from_secs(60));
                Ok(Vec::new())
            }
        }
        let monitor = Monitor::start(Stuck, || {});
        thread::sleep(Duration::from_millis(20));
        let start = Instant::now();
        drop(monitor);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
