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
mod signals;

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
        Box::new(move |cc| {
            close_on_signals(cc.egui_ctx.clone());
            Ok(Box::new(app::ProbeApp::new(cc.egui_ctx.clone(), demo)))
        }),
    )
    // `eframe::Error` is not `Send + Sync`; keep the message.
    .map_err(|err| anyhow::anyhow!("failed to open the window: {err}"))
}

/// `SIGINT` and `SIGTERM` close the window like its close button does.
fn close_on_signals(ctx: eframe::egui::Context) {
    let registered = signals::on_termination(move || {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
        ctx.request_repaint();
        // A hidden window may get no frame to act on it. Nothing is unsaved.
        std::thread::sleep(std::time::Duration::from_secs(2));
        std::process::exit(0);
    });
    if let Err(error) = registered {
        eprintln!("signals will end the app abruptly: {error}");
    }
}
