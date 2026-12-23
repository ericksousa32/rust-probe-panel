//! `rust-probe-panel` binary: egui/eframe desktop window.
//!
//! `--demo` shows fictional data instead of reading this machine.

mod app;
mod filter;
mod loader;
mod mock;
mod nav;
mod privileged;
mod sensors;
mod sheet;

fn main() -> anyhow::Result<()> {
    let demo = std::env::args().skip(1).any(|arg| arg == "--demo");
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
        Box::new(move |cc| Ok(Box::new(app::ProbeApp::new(cc.egui_ctx.clone(), demo)))),
    )
    // `eframe::Error` is not `Send + Sync`; keep the message.
    .map_err(|err| anyhow::anyhow!("failed to open the window: {err}"))
}
