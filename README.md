# rust-probe-panel

A modular Linux system profiler, real-time sensor monitor, and hardware stress-testing suite, written in Rust. It brings **hardware and software inventory**, **live sensor telemetry**, **reproducible benchmarks** and **stress tests** into one desktop app.

> **Status: Stage 1, foundation.** The app shows **sample data (mock)**. Real sensor reads, benchmarks and stress tests come in Stages 2 to 6.

## Architecture

The project is a Cargo workspace with one crate per responsibility. The UI is kept apart from the workers, so a heavy thermal or memory load cannot freeze the window.

| Crate | Responsibility |
|-------|----------------|
| `model` | Shared `serde` types: inventory, time-series samples, test results and the report format. |
| `core-info` | Static inventory of hardware, kernel, drivers and the graphical environment. |
| `telemetry` | Collection of temperatures, clocks, voltages, fan speeds and usage, with a circular history. |
| `stress` | Load orchestrator (CPU, RAM, GPU, storage) with clean cancellation and a watchdog. |
| `bench` | Benchmark suites (memory, CPU, storage) with statistics and environment metadata. |
| `report` | Report export and comparison (JSON now; Markdown and HTML later). |
| `ui` | Desktop interface in `egui`/`eframe`; builds the `rust-probe-panel` binary. |

## Interface

- **Sidebar tree:** Summary, CPU, Memory, Motherboard/BIOS, Storage, GPU, Network, OS/Kernel, Sensors, Benchmarks and Stress, grouped under Hardware, Software, Monitoring and Tests.
- **Summary** opens on the "Overview" screen.
- **Top bar:** shows "No alerts" or "No active tests".
- A "SAMPLE DATA (mock)" banner marks the data as fake for now.

## Roadmap

1. **Stage 1, workspace foundation and data model** (current): skeleton, types, reports and the UI shell.
2. **Stage 2, static inventory:** CPU, memory, motherboard, storage, PCIe and software.
3. **Stage 3, real-time telemetry:** reads from `/sys`, `/proc` and `hwmon`, with throttling detection.
4. **Stage 4, reproducible benchmarks:** CPU, memory bandwidth and latency, and I/O in explicit test directories.
5. **Stage 5, stress testing:** CPU, RAM (with integrity checks) and GPU, with temperature limits and automatic stop.
6. **Stage 6, reports and packaging:** snapshots, comparison between runs, a headless CLI mode and permission docs.

## Build and test

Tests run in a disposable container, so nothing is installed on your system. The `--locked` flag makes sure `Cargo.lock` is respected:

```sh
podman run --rm -v "$PWD":/src:ro,Z -w /src \
  -e CARGO_TARGET_DIR=/tmp/target \
  docker.io/library/rust:latest \
  sh -c 'rustup component add rustfmt clippy && \
         cargo fmt --all -- --check && \
         cargo clippy --workspace --all-targets --locked -- -D warnings && \
         cargo test --workspace --locked'
```

- The minimum supported Rust version (MSRV) is declared as **1.96** in `rust-version` in `Cargo.toml`.
- The build does not need system development libraries.

## Run the app

To **open the window** on your host, you need these runtime libraries:

- A graphics driver that exposes **Vulkan** (`libvulkan`) or **OpenGL/EGL**. The app renders through `wgpu` (Vulkan), with OpenGL/EGL as a fallback.
- `libxkbcommon`, plus `libwayland-client` for Wayland, or the X11 libraries (`libX11`, `libxkbcommon-x11`) for X11.

The libraries are loaded at runtime, so the build itself does not need them.

> **Not yet validated:** this list comes from the dependency design (`eframe` uses `wgpu`, with an OpenGL/EGL fallback). It has not been tested on a real desktop session yet.

Then, from the project directory with Rust installed:

```sh
cargo run -p ui --release --locked
```

**Privileges:** the app should not run as `root`. Future privileged reads (for example SMBIOS/DMI or NVMe SMART) will go through a small, separate helper with limited permissions (polkit or capabilities).

## License

GPL-3.0-only. See [LICENSE](LICENSE).
