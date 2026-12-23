//! Main window state and rendering.

use crate::filter::{self, Query};
use crate::loader::{CollectorFailed, Loader, Snapshot};
use crate::mock;
use crate::nav::{Section, TREE};
use crate::privileged::{Availability, Request, SampleExecutor, SystemExecutor};
use crate::sensors::Monitor;
use crate::sheet::{self, Entry, Key};
use eframe::egui::{self, Color32, RichText};
use model::privileged::has_restricted;
use std::sync::Arc;
use telemetry::{DemoCollector, SysRoot, SystemCollector};

// Button labels use only glyphs of the fonts built into egui.
const CLOSE: &str = "×";
const HIDE_MENU: &str = "Hide menu";
const SHOW_MENU: &str = "Show menu";
const CHECK_AGAIN: &str = "Check again";

enum State {
    Loading(Loader),
    Ready,
    Failed,
}

pub struct ProbeApp {
    selected: Section,
    search: String,
    sidebar_open: bool,
    state: State,
    inventory: model::Inventory,
    /// Empty until the collection finishes.
    entries: Vec<Entry>,
    problems: Vec<String>,
    /// `true` while the displayed data comes from `mock`.
    is_mock: bool,
    /// Permission to read what is restricted.
    request: Request,
    /// Live sensors.
    sensors: Monitor,
}

impl ProbeApp {
    pub fn new(ctx: egui::Context, demo: bool) -> Self {
        let repaint = ctx.clone();
        let wake = move || repaint.request_repaint();
        let sensors = if demo {
            Monitor::start(DemoCollector::default(), wake)
        } else {
            Monitor::start(SystemCollector::new(SysRoot::system()), wake)
        };
        let collect = move || {
            if demo {
                Snapshot {
                    inventory: mock::inventory(),
                    problems: Vec::new(),
                }
            } else {
                Snapshot::from_system()
            }
        };
        Self {
            selected: Section::Summary,
            search: String::new(),
            sidebar_open: true,
            state: State::Loading(Loader::spawn(collect, move || ctx.request_repaint())),
            inventory: model::Inventory::default(),
            entries: Vec::new(),
            problems: Vec::new(),
            is_mock: demo,
            sensors,
            request: Request::new(if demo {
                Arc::new(SampleExecutor)
            } else {
                Arc::new(SystemExecutor)
            }),
        }
    }

    fn poll_collection(&mut self) {
        let State::Loading(loader) = &self.state else {
            return;
        };
        match loader.poll() {
            None => {}
            Some(Ok(snapshot)) => {
                self.inventory = snapshot.inventory;
                self.problems = snapshot.problems;
                self.state = State::Ready;
                self.rebuild_entries();
            }
            Some(Err(CollectorFailed)) => self.state = State::Failed,
        }
    }

    fn poll_request(&mut self) {
        if let Some(report) = self.request.poll() {
            let applied = report.apply(&mut self.inventory);
            self.request.applied(applied);
            self.rebuild_entries();
        }
    }

    fn poll_sensors(&mut self) {
        if self.sensors.refresh() {
            self.rebuild_entries();
        }
    }

    /// Everything the search looks at.
    fn rebuild_entries(&mut self) {
        self.entries = sheet::inventory_entries(&self.inventory);
        self.entries.extend(self.sensors.entries());
    }

    fn shows_permission_banner(&self) -> bool {
        matches!(self.state, State::Ready)
            && !self.request.dismissed
            && has_restricted(&self.inventory)
    }

    fn permission_banner(&mut self, ui: &mut egui::Ui) {
        const ORANGE: Color32 = Color32::from_rgb(230, 126, 34);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(CLOSE)
                    .on_hover_text("Hide until the app restarts")
                    .clicked()
                {
                    self.request.dismissed = true;
                }
                let why_not = self.request.availability().explanation();
                let waiting = self.request.is_waiting();
                let checking = self.request.is_checking();
                let unavailable = why_not
                    .is_some_and(|_| self.request.availability() != Availability::SampleData);
                if unavailable
                    && ui
                        .add_enabled(!checking, egui::Button::new(CHECK_AGAIN))
                        .clicked()
                {
                    let ctx = ui.ctx().clone();
                    self.request.recheck(move || ctx.request_repaint());
                }
                let button = ui.add_enabled(
                    why_not.is_none() && !waiting && !checking,
                    egui::Button::new("Read with administrator rights"),
                );
                if button.clicked() {
                    let ctx = ui.ctx().clone();
                    self.request.start(move || ctx.request_repaint());
                }
                // The text takes what the buttons leave, and wraps.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if waiting || checking {
                        ui.spinner();
                    }
                    let text = if waiting {
                        "Waiting for authorization…"
                    } else if checking {
                        "Checking the helper…"
                    } else if let Some(problem) = self.request.problem() {
                        problem
                    } else {
                        why_not.unwrap_or(
                            "Administrator rights are needed to read some information \
                             (serial numbers and memory modules).",
                        )
                    };
                    ui.add(egui::Label::new(RichText::new(text).color(ORANGE)).wrap());
                });
            });
        });
        ui.add_space(4.0);
    }

    fn alert_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = if self.sidebar_open {
                HIDE_MENU
            } else {
                SHOW_MENU
            };
            if ui
                .button(label)
                .on_hover_text("Show or hide navigation")
                .clicked()
            {
                self.sidebar_open = !self.sidebar_open;
            }
            ui.separator();
            // Reserved for critical alerts (throttling, ECC, power), fed by
            // telemetry from stage 3 on.
            ui.weak("No alerts");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak("No active tests");
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Search… (e.g. memory, nvme)")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);

        let query = Query::new(&self.search);
        let groups = filter::filter_tree(TREE, &query, &self.entries);
        let shown = filter::effective_section(&groups, self.selected);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if groups.is_empty() {
                ui.weak("No matches.");
            }
            for group in groups {
                match group.title {
                    None => {
                        for section in group.sections {
                            self.section_item(ui, section, shown);
                        }
                    }
                    Some(title) => {
                        // While searching, force groups open so the results are visible.
                        let open = (!query.is_empty()).then_some(true);
                        egui::CollapsingHeader::new(title)
                            .default_open(true)
                            .open(open)
                            .show(ui, |ui| {
                                for section in group.sections {
                                    self.section_item(ui, section, shown);
                                }
                            });
                    }
                }
            }
        });
    }

    fn section_item(&mut self, ui: &mut egui::Ui, section: Section, shown: Option<Section>) {
        if ui
            .selectable_label(shown == Some(section), section.label())
            .clicked()
        {
            self.selected = section;
        }
    }

    fn main_area(&mut self, ui: &mut egui::Ui) {
        if self.is_mock {
            egui::Frame::new()
                .fill(Color32::from_rgb(90, 70, 0))
                .inner_margin(6.0)
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("SAMPLE DATA (mock) · started with --demo")
                            .color(Color32::WHITE)
                            .strong(),
                    );
                });
            ui.add_space(6.0);
        }
        match self.state {
            State::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading hardware information…");
                });
                self.sensors.watch(false);
                return;
            }
            State::Failed => {
                ui.label("Hardware information could not be collected. Restart the app to retry.");
                self.sensors.watch(false);
                return;
            }
            State::Ready => {}
        }
        let query = Query::new(&self.search);
        let groups = filter::filter_tree(TREE, &query, &self.entries);
        let Some(shown) = filter::effective_section(&groups, self.selected) else {
            ui.weak("No matches.");
            self.sensors.watch(false);
            return;
        };
        self.sensors.watch(shown == Section::Sensors);
        let title = match shown {
            Section::Summary => "Overview",
            section => section.label(),
        };
        ui.heading(title);
        ui.separator();

        let scroll = match shown {
            // Its table can be wider than a small window.
            Section::Sensors => egui::ScrollArea::both().auto_shrink(false),
            _ => egui::ScrollArea::vertical(),
        };
        scroll.show(ui, |ui| match shown {
            Section::Summary => self.overview(ui),
            Section::Sensors => self.sensors.show(ui, &query, &self.entries),
            Section::Benchmarks => planned(ui, "Benchmark suite", 4),
            Section::Stress => planned(ui, "Stress tests", 5),
            section => self.sheet(ui, section),
        });
    }

    fn overview(&self, ui: &mut egui::Ui) {
        let value = |key| sheet::lookup(&self.entries, key);
        let cards: [(&str, String); 6] = [
            (
                "CPU",
                format!(
                    "{} · {} cores / {} threads",
                    value(Key::CpuModel),
                    value(Key::CpuCores),
                    value(Key::CpuThreads)
                ),
            ),
            ("Memory", value(Key::MemoryTotal)),
            ("Motherboard", value(Key::BoardModel)),
            (
                "Storage",
                format!("{} device(s)", self.inventory.storage.len()),
            ),
            ("GPU", value(Key::GpuModel)),
            (
                "System",
                format!(
                    "{} · kernel {}",
                    value(Key::Distribution),
                    value(Key::Kernel)
                ),
            ),
        ];
        egui::Grid::new("overview")
            .num_columns(2)
            .striped(true)
            .spacing([24.0, 8.0])
            .show(ui, |ui| {
                for (title, value) in cards {
                    ui.label(RichText::new(title).strong());
                    ui.label(value);
                    ui.end_row();
                }
            });
        if !self.problems.is_empty() {
            ui.add_space(12.0);
            let title = format!(
                "Some information could not be read ({})",
                self.problems.len()
            );
            egui::CollapsingHeader::new(title).show(ui, |ui| {
                for problem in &self.problems {
                    ui.label(problem);
                }
            });
        }
    }

    fn sheet(&self, ui: &mut egui::Ui, section: Section) {
        let query = Query::new(&self.search);
        let rows = filter::visible_entries(&query, section, &self.entries);
        if rows.is_empty() {
            ui.weak("Nothing detected on this system.");
            return;
        }
        // Long values (CPU flags) wrap instead of widening the sheet.
        let column = (ui.available_width() / 3.0).max(160.0);
        egui::Grid::new(("sheet", section))
            .max_col_width(column)
            .num_columns(3)
            .striped(true)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Field").strong());
                ui.label(RichText::new("Value").strong());
                ui.label(RichText::new("Source").strong());
                ui.end_row();
                for entry in rows {
                    ui.label(&entry.key);
                    ui.add(egui::Label::new(&entry.value).wrap());
                    ui.weak(entry.source.as_deref().unwrap_or("—"));
                    ui.end_row();
                }
            });
    }
}

fn planned(ui: &mut egui::Ui, what: &str, stage: u8) {
    ui.weak(format!("{what}: available from Stage {stage}."));
}

impl eframe::App for ProbeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_collection();
        self.poll_request();
        self.poll_sensors();
        if ui.input(|i| i.viewport().close_requested()) {
            self.sensors.cancel();
        }
        egui::Panel::top("alerts").show(ui, |ui| self.alert_bar(ui));
        if self.shows_permission_banner() {
            egui::Panel::top("permission").show(ui, |ui| self.permission_banner(ui));
        }
        // Local copy: the panel may change the state (drag to close) while the
        // closure borrows `self`.
        let mut sidebar_open = self.sidebar_open;
        egui::Panel::left("navigation")
            .resizable(true)
            .default_size(220.0)
            .show_collapsible(ui, &mut sidebar_open, |ui| self.sidebar(ui));
        self.sidebar_open = sidebar_open;
        egui::CentralPanel::default().show(ui, |ui| self.main_area(ui));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::privileged::tests::{exit, fake, success};

    #[test]
    fn sensors_only_repaint_the_window_while_they_are_drawn() {
        let ctx = egui::Context::default();
        let mut app = ProbeApp::new(ctx.clone(), true);
        let frame = |app: &mut ProbeApp| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.poll_collection();
                app.main_area(ui);
            });
            output.textures_delta.clear();
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while matches!(app.state, State::Loading(_)) {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app);
        }
        app.selected = Section::Sensors;
        frame(&mut app);
        assert!(app.sensors.is_watching());
        app.search = "no such thing".into();
        frame(&mut app);
        assert!(!app.sensors.is_watching());
        app.search.clear();
        frame(&mut app);
        assert!(app.sensors.is_watching());
        app.state = State::Failed;
        frame(&mut app);
        assert!(!app.sensors.is_watching());
    }

    /// Renders frames without a window until the collection is picked up.
    #[test]
    fn renders_loading_then_every_section() {
        let ctx = egui::Context::default();
        let mut app = ProbeApp::new(ctx.clone(), true);
        let frame = |app: &mut ProbeApp| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.poll_collection();
                app.main_area(ui);
            });
            // There is no renderer to upload textures to.
            output.textures_delta.clear();
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while matches!(app.state, State::Loading(_)) {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app);
        }
        assert!(matches!(app.state, State::Ready));
        for group in TREE {
            for &section in group.sections {
                app.selected = section;
                frame(&mut app);
            }
        }
        app.problems.push("storage: example".into());
        app.selected = Section::Summary;
        frame(&mut app);
    }

    #[test]
    fn permission_fills_the_restricted_fields_and_removes_the_banner() {
        let ctx = egui::Context::default();
        let mut app = ProbeApp::new(ctx.clone(), true);
        let (fake, answer) = fake(Availability::Ready);
        app.request = Request::new(fake);
        let frame = |app: &mut ProbeApp| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.poll_collection();
                app.poll_request();
                if app.shows_permission_banner() {
                    app.permission_banner(ui);
                }
            });
            output.textures_delta.clear();
        };
        let wait = |app: &mut ProbeApp, done: fn(&ProbeApp) -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !done(app) {
                assert!(std::time::Instant::now() < deadline);
                frame(app);
            }
        };
        wait(&mut app, |app| matches!(app.state, State::Ready));
        assert!(app.shows_permission_banner());

        for result in [exit(126, ""), exit(127, "")] {
            answer.send(result).unwrap();
            app.request.start(|| {});
            wait(&mut app, |app| !app.request.is_waiting());
            assert!(app.shows_permission_banner());
        }

        app.request.start(|| {});
        frame(&mut app);
        answer.send(success()).unwrap();
        wait(&mut app, |app| !app.request.is_waiting());
        assert!(!app.shows_permission_banner());
        assert!(
            app.entries
                .iter()
                .any(|e| e.key == "System serial" && e.value == "FIXTURE")
        );
    }

    #[test]
    fn a_failed_read_after_authorization_is_explained() {
        use model::privileged::{HelperReport, PROTOCOL_VERSION, Reading};
        let mut app = ProbeApp::new(egui::Context::default(), true);
        app.state = State::Ready;
        app.inventory = mock::inventory();
        let (fake, answer) = fake(Availability::Ready);
        app.request = Request::new(fake);
        let mut report = HelperReport {
            protocol_version: PROTOCOL_VERSION,
            system_serial: Reading::Failed,
            board_serial: Reading::Failed,
            chassis_serial: Reading::Failed,
            memory_modules: Reading::Failed,
        };
        let ask = |app: &mut ProbeApp, report: &HelperReport| {
            answer
                .send(exit(0, serde_json::to_vec(report).unwrap()))
                .unwrap();
            app.request.start(|| {});
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while app.request.is_waiting() {
                assert!(std::time::Instant::now() < deadline);
                app.poll_request();
            }
            app.request.problem().unwrap_or_default()
        };
        assert!(ask(&mut app, &report).ends_with("the information could not be read."));
        report.system_serial = Reading::Value("FIXTURE".into());
        assert!(ask(&mut app, &report).contains("only part"));
        assert!(app.entries.iter().any(|e| e.value == "FIXTURE"));
        // The same partial answer again, then one with nothing at all.
        assert!(ask(&mut app, &report).contains("only part"));
        report.system_serial = Reading::Failed;
        assert!(ask(&mut app, &report).contains("only part"));
        assert!(app.shows_permission_banner());
    }

    #[test]
    fn interface_glyphs_exist_in_the_bundled_fonts() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        // Button labels plus the punctuation used in texts.
        let text = [CLOSE, HIDE_MENU, SHOW_MENU, CHECK_AGAIN, "…·—"].concat();
        let font = egui::FontId::proportional(14.0);
        for c in text.chars() {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, c)), "{c:?}");
        }
    }

    #[test]
    fn the_banner_stays_closed_once_dismissed() {
        let mut app = ProbeApp::new(egui::Context::default(), true);
        app.state = State::Ready;
        app.inventory = mock::inventory();
        assert!(app.shows_permission_banner());
        app.request.dismissed = true;
        assert!(!app.shows_permission_banner());
    }
}
