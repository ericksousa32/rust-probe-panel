//! Main window state and rendering.

use crate::filter::{self, Query};
use crate::mock;
use crate::nav::{Section, TREE};
use crate::sheet::{self, Entry, Key};
use eframe::egui::{self, Color32, RichText};

pub struct ProbeApp {
    selected: Section,
    search: String,
    sidebar_open: bool,
    inventory: model::Inventory,
    entries: Vec<Entry>,
    /// `true` while the displayed data comes from `mock`.
    is_mock: bool,
}

impl ProbeApp {
    pub fn new() -> Self {
        let inventory = mock::inventory();
        let entries = sheet::inventory_entries(&inventory);
        Self {
            selected: Section::Summary,
            search: String::new(),
            sidebar_open: true,
            inventory,
            entries,
            is_mock: true,
        }
    }

    fn alert_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let icon = if self.sidebar_open { "◀" } else { "☰" };
            if ui
                .button(icon)
                .on_hover_text("Show/hide navigation")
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
                        RichText::new("SAMPLE DATA (mock) · real collection arrives in Stage 2")
                            .color(Color32::WHITE)
                            .strong(),
                    );
                });
            ui.add_space(6.0);
        }
        let query = Query::new(&self.search);
        let groups = filter::filter_tree(TREE, &query, &self.entries);
        let Some(shown) = filter::effective_section(&groups, self.selected) else {
            ui.weak("No matches.");
            return;
        };
        let title = match shown {
            Section::Summary => "Overview",
            section => section.label(),
        };
        ui.heading(title);
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| match shown {
            Section::Summary => self.overview(ui),
            Section::Sensors => planned(ui, "Real-time telemetry", 3),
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
    }

    fn sheet(&self, ui: &mut egui::Ui, section: Section) {
        let query = Query::new(&self.search);
        let rows = filter::visible_entries(&query, section, &self.entries);
        if rows.is_empty() {
            ui.weak("Nothing detected on this system.");
            return;
        }
        egui::Grid::new(("sheet", section))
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
                    ui.label(&entry.value);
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
        egui::Panel::top("alerts").show(ui, |ui| self.alert_bar(ui));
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
