//! Estado e renderização da janela principal.

use crate::filter::{self, Query};
use crate::mock;
use crate::nav::{Section, TREE};
use crate::sheet::{self, Entry};
use eframe::egui::{self, Color32, RichText};

pub struct ProbeApp {
    selected: Section,
    search: String,
    sidebar_open: bool,
    inventory: model::Inventory,
    entries: Vec<Entry>,
    /// `true` enquanto os dados exibidos vierem de `mock`.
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
                .on_hover_text("Mostrar/ocultar navegação")
                .clicked()
            {
                self.sidebar_open = !self.sidebar_open;
            }
            ui.separator();
            // Reservado para alertas críticos (throttling, ECC, energia) —
            // alimentado pela telemetria a partir da Etapa 3.
            ui.weak("Sem alertas");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak("Nenhum teste ativo");
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Buscar… (ex.: memoria, nvme)")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);

        let query = Query::new(&self.search);
        let groups = filter::filter_tree(TREE, &query, &self.entries);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if groups.is_empty() {
                ui.weak("Nada encontrado.");
            }
            for group in groups {
                match group.title {
                    None => {
                        for section in group.sections {
                            ui.selectable_value(&mut self.selected, section, section.label());
                        }
                    }
                    Some(title) => {
                        // Com busca ativa, força os grupos abertos para mostrar os resultados.
                        let open = (!query.is_empty()).then_some(true);
                        egui::CollapsingHeader::new(title)
                            .default_open(true)
                            .open(open)
                            .show(ui, |ui| {
                                for section in group.sections {
                                    ui.selectable_value(
                                        &mut self.selected,
                                        section,
                                        section.label(),
                                    );
                                }
                            });
                    }
                }
            }
        });
    }

    fn main_area(&mut self, ui: &mut egui::Ui) {
        if self.is_mock {
            egui::Frame::new()
                .fill(Color32::from_rgb(90, 70, 0))
                .inner_margin(6.0)
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("DADOS DE EXEMPLO (mock) — a coleta real chega na Etapa 2")
                            .color(Color32::WHITE)
                            .strong(),
                    );
                });
            ui.add_space(6.0);
        }
        ui.heading(self.selected.label());
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| match self.selected {
            Section::Summary => self.overview(ui),
            Section::Sensors => planned(ui, "Telemetria em tempo real", 3),
            Section::Benchmarks => planned(ui, "Suíte de benchmarks", 4),
            Section::Stress => planned(ui, "Testes de estresse", 5),
            section => self.sheet(ui, section),
        });
    }

    fn overview(&self, ui: &mut egui::Ui) {
        let first = |section: Section, key: &str| {
            self.entries
                .iter()
                .find(|e| e.section == section && e.key.ends_with(key))
                .map_or("indisponível", |e| e.value.as_str())
        };
        let cards: [(&str, String); 6] = [
            (
                "CPU",
                format!(
                    "{} · {} núcleos / {} threads",
                    first(Section::Cpu, "Modelo"),
                    first(Section::Cpu, "Núcleos físicos"),
                    first(Section::Cpu, "Threads lógicas")
                ),
            ),
            ("Memória", first(Section::Memory, "Total").to_owned()),
            (
                "Placa-mãe",
                first(Section::Board, "Modelo da placa").to_owned(),
            ),
            (
                "Armazenamento",
                format!("{} dispositivo(s)", self.inventory.storage.len()),
            ),
            ("GPU", first(Section::Gpu, "Modelo").to_owned()),
            (
                "Sistema",
                format!(
                    "{} · kernel {}",
                    first(Section::Os, "Distribuição"),
                    first(Section::Os, "Kernel")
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
            ui.weak("Nenhum item para exibir.");
            return;
        }
        egui::Grid::new(("sheet", section))
            .num_columns(3)
            .striped(true)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Campo").strong());
                ui.label(RichText::new("Valor").strong());
                ui.label(RichText::new("Origem").strong());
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
    ui.weak(format!("{what}: disponível a partir da Etapa {stage}."));
}

impl eframe::App for ProbeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("alerts").show(ui, |ui| self.alert_bar(ui));
        // Cópia local: o painel pode alterar o estado (arrastar para fechar)
        // enquanto o closure empresta `self`.
        let mut sidebar_open = self.sidebar_open;
        egui::Panel::left("navigation")
            .resizable(true)
            .default_size(220.0)
            .show_collapsible(ui, &mut sidebar_open, |ui| self.sidebar(ui));
        self.sidebar_open = sidebar_open;
        egui::CentralPanel::default().show(ui, |ui| self.main_area(ui));
    }
}
