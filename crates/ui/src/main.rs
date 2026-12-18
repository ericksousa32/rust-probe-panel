//! Binário `rust-probe-panel`: janela desktop em egui/eframe.

mod app;
mod filter;
mod mock;
mod nav;
mod sheet;

fn main() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Rust Probe Panel")
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "rust-probe-panel",
        options,
        Box::new(|_cc| Ok(Box::new(app::ProbeApp::new()))),
    )
    // `eframe::Error` não é `Send + Sync`; preserva a mensagem.
    .map_err(|err| anyhow::anyhow!("falha ao abrir a janela: {err}"))
}
