# rust-probe-panel

A modular Linux system profiler, real-time sensor monitor, and hardware stress-testing suite, written in Rust. It brings **hardware and software inventory**, **live sensor telemetry**, **reproducible benchmarks** and **stress tests** into one desktop app.

> **Status: Stage 2, static inventory (in progress); Stage 3, live sensors (in progress).** The app shows **real inventory** for CPU, memory, motherboard/BIOS, storage, GPU, network and OS. It reads `/sys`, `/proc` and `/etc/os-release` without root and without running external commands. Root-only fields can be read with an optional, one-click helper (see [Privileged helper](#privileged-helper)). The Sensors screen shows live readings (see [Sensors](#sensors)). Benchmarks and stress tests are still placeholders.

## Architecture

The project is a Cargo workspace with one crate per responsibility. The UI is kept apart from the workers, so a heavy thermal or memory load cannot freeze the window.

| Crate | Responsibility |
|-------|----------------|
| `model` | Shared `serde` types: inventory, time-series samples, test results, the report format and the helper's report. |
| `core-info` | Static inventory read from `/sys`, `/proc` and `/etc/os-release`: CPU, memory, board/BIOS, storage, GPU, network and OS. |
| `helper` | The privileged helper `rust-probe-helper`. Runs once as root through `pkexec`, reads serial numbers and memory modules, prints one JSON report and exits. |
| `telemetry` | Live sensor readings from `/sys`, `/proc` and `hwmon`, with a 15-minute history sampled every second (Stage 3, in progress). |
| `stress` | Load orchestrator (CPU, RAM, GPU, storage) with clean cancellation and a watchdog. Not implemented yet (Stage 5). |
| `bench` | Benchmark suites (memory, CPU, storage) with statistics and environment metadata. Not implemented yet (Stage 4). |
| `report` | Report export and comparison (JSON now; Markdown and HTML later). |
| `ui` | Desktop interface in `egui`/`eframe`; builds the `rust-probe-panel` binary. |

## Interface

- **Sidebar tree:** Summary, CPU, Memory, Motherboard/BIOS, Storage, GPU, Network, OS/Kernel, Sensors, Benchmarks and Stress, grouped under Hardware, Software, Monitoring and Tests.
- **Summary** opens on the "Overview" screen.
- **Top bar:** shows "No alerts" or "No active tests".
- **Sensors** shows live readings (see [Sensors](#sensors)).
- **Benchmarks and Stress** show an "available from Stage N" note for now.
- Fields that need root show **"Requires elevated privileges"**. A banner offers the **"Read with administrator rights"** button, which reads them once per click.
- A field with no value on this system shows **"unavailable"**, for example the base clock when the kernel does not publish it.

## Demo mode

Run the app with `--demo` to see sample data instead of your machine's data. A "SAMPLE DATA (mock)" banner stays on screen in this mode, and the privileged button is disabled.

## Sensors

The **Sensors** screen shows live readings. It refreshes every second and never asks for a password.

| Column | Meaning |
|--------|---------|
| Sensor | Name of the reading |
| Current | Latest value |
| Minimum, Maximum | Lowest and highest value seen in this session (since the app started) |
| Source | The file path the value was read from |

Readings come from:

- **hwmon** (`/sys/class/hwmon`): temperatures, fan speeds, voltages, currents, power and frequencies.
- **`/proc/stat`**: CPU usage, from the change between two samples.
- **cpufreq** (`/sys/devices/system/cpu/cpu*/cpufreq`): current frequency of each CPU.
- **`/proc/meminfo`**: RAM and swap in use.
- **GPU sysfs** (`/sys/class/drm`): AMD (`amdgpu`) usage and memory values; Intel (`i915` and `xe`) reports only the GPU frequency, and only when hwmon does not already report one.
- **Thermal zones** (`/sys/class/thermal`): extra temperatures, in addition to hwmon.

A reading shows one of these states instead of a value:

| State | Meaning |
|-------|---------|
| Not present | A sensor seen earlier in this session is no longer reported. Its row stays, with the minimum and maximum seen so far |
| Not updating | No new value for more than 3 seconds |
| Waiting… | Rates and usage need a second sample first |
| Read failed | The file could not be read, or did not hold a number |
| Invalid reading | The number is impossible for this kind of sensor |
| Device asleep | The device is suspended, so it was not woken up to be read |
| Requires elevated privileges | Reading this value needs root |

Limitations:

- The proprietary NVIDIA driver is not supported yet.
- Motherboard sensors depend on the kernel driver for your chip. If that driver is not loaded, the sensors are missing. The app does not load kernel modules.
- Intel GPU support is tested only with fixture files, not on real Intel hardware.
- Graphs and alerts do not exist yet. The Sensors screen shows values only.

## Optional dependency

- **`pci.ids`** (package `hwdata`) gives device names for PCI hardware. Without it:
  - well-known vendors (AMD, Intel, NVIDIA, Realtek, Broadcom, Samsung, Red Hat, VMware, QEMU) show a short vendor name, followed by `device 0x…` with the hexadecimal device ID;
  - other vendors show `vendor 0x…` and `device 0x…`.

## Privileged helper

Some fields need root: the three DMI serial numbers (system, board, chassis) and the memory module details from the SMBIOS table. The app itself never runs as root. Instead:

- **What is read:** `/sys/class/dmi/id` (serial numbers) and `/sys/firmware/dmi/tables/DMI` (memory modules). Nothing else.
- **When:** only when you click **"Read with administrator rights"**, and once per click. The helper then exits.
- **What it does not do:** it takes no arguments, reads no input or environment variables, writes no files, runs no other commands and opens no network connections. It has a 10-second deadline.
- **Authorization:** `pkexec` asks for an administrator password through polkit. The policy (`io.github.ericksousa32.rust-probe-panel.policy`) does not allow it for inactive sessions or without a password; an active session must enter an administrator password.

### Installing

The helper is not installed by default. The button stays disabled until it is.

```sh
# 1. Build as your normal user (no root needed)
cargo build --release --locked -p helper

# 2. Install as root (the script does not compile and does not call sudo)
sudo packaging/install-helper.sh
```

The script uses `target/release/rust-probe-helper` by default. To install a helper binary from another place, pass its path as an argument, for example `sudo packaging/install-helper.sh /tmp/out/rust-probe-helper`. Replace the example path with your own.

### Building without cargo on the host (container)

If you do not want Rust on your system, build in a container from the repository root. `:Z` relabels the mounted folder for SELinux, which also changes the labels of your project files. Run `restorecon -RF .` afterwards to restore them. `:Z` also makes the folder private to this container: other containers that use the same folder lose access to it, so use it only for this build.

```sh
podman run --rm -v "$PWD:/src:Z" -w /src rust:1.96 \
  cargo build --release --locked -p helper -p ui
```

The output is in `target/release/`. Start the app with `target/release/rust-probe-panel` (it needs a desktop session and the runtime libraries from [Run the app](#run-the-app)). Install the helper with `sudo packaging/install-helper.sh` as above. The `target/` folder is written by the container, so check its owner before reusing it on the host.

The install script copies two files, and only these two:

| File | Owner | Mode |
|------|-------|------|
| `/usr/libexec/rust-probe-panel/rust-probe-helper` | `root:root` | `0755`, not setuid |
| `/usr/share/polkit-1/actions/io.github.ericksousa32.rust-probe-panel.policy` | `root:root` | `0644` |

Before copying, it shows what it will install. It also refuses to continue if the helper or policy is missing, if `pkexec` is missing, if `/usr` is read-only, if any destination path is a symlink, or if a destination file is a directory. It creates only missing system folders (mode `0755`) and leaves existing ones unchanged. If `/usr/libexec/rust-probe-panel` or `/usr/share/polkit-1/actions` already exists and is not owned by `root:root`, or is writable by group or others, it refuses before copying anything and prints the command to fix the owner and mode. It does not change them for you. On SELinux systems it restores the file labels with `restorecon`. Running it again is safe.

After installing, press **Check again** in the app; you do not need to restart it. Update the app and the helper together so both are the same version.

### Updating

Build again, then run the install script again. It replaces the two files with the new versions.

### Removing

```sh
sudo packaging/uninstall-helper.sh
```

It removes the two files above, and the `/usr/libexec/rust-probe-panel` folder only if it is empty. It never removes anything else, and it refuses to remove symlinks.

### Requirements

- `pkexec` at `/usr/bin/pkexec`, and the `polkitd` service it talks to (started by the system bus on demand). Packages: `polkit` on Fedora; `pkexec` and `polkitd` on Ubuntu.
- A polkit authentication agent running in your desktop session, so the password dialog can appear. Most desktops start one automatically.

### Troubleshooting

| What you see | Cause and fix |
|--------------|---------------|
| The button is disabled, with "The privileged helper is not installed." | Run `sudo packaging/install-helper.sh` (see [Installing](#installing)). |
| The button is disabled, with "pkexec (polkit) is not installed on this system." | Install `polkit` (Fedora), or `pkexec` and `polkitd` (Ubuntu). |
| The button is disabled, with "The installed helper is not protected…" | The helper or one of its folders is not owned by root, or is writable by group or others. Fix the owner and mode of the folder (`sudo chown root:root DIR && sudo chmod 0755 DIR`), then run the install script again. The script refuses to install over an unsafe folder and does not fix it for you. |
| "Permission was not granted…" under the banner | The password was not given or the dialog was closed, no polkit agent is running, or the helper could not start. Start the desktop's polkit agent, then try again. |
| "Permission was granted, but the information could not be read." | Authorization worked, but the helper could not read any value on this computer. Press the button again; if it repeats, the firmware does not expose these values to the helper. |
| "Permission was granted, but only part of the information could be read." | Some values could not be read. The values shown are correct; the ones that could not be read keep showing "Requires elevated privileges". |
| "The privileged helper returned invalid data." | Usually the app and the helper are different versions. Reinstall the helper from the same build as the app (see [Updating](#updating)), then try again. |
| `install-helper.sh` says `/usr` is read-only | Your system mounts `/usr` read-only (immutable distros). The helper cannot be installed there with these scripts. |

## Known limitations

- **Mesa** is detected from the installed `libgallium` library. It is not detected on Flatpak or NixOS layouts.
- **Base clock** shows "unavailable" when the kernel does not publish it.
- **GPU link** on some AMD cards shows the slot link, not the card's own link, because AMD cards put a PCIe switch in front of the GPU.

## Roadmap

1. **Stage 1, workspace foundation and data model** (done): skeleton, types, reports and the UI shell.
2. **Stage 2, static inventory** (in progress): real CPU, memory, board/BIOS, storage, GPU, network and OS data, plus the one-click privileged helper for root-only fields. Stage 2 is not complete until the helper has been tested on a real desktop.
3. **Stage 3, real-time telemetry** (in progress): live readings from `/sys`, `/proc` and `hwmon`. Throttling detection is still planned.
4. **Stage 4, reproducible benchmarks:** CPU, memory bandwidth and latency, and I/O in explicit test directories.
5. **Stage 5, stress testing:** CPU, RAM (with integrity checks) and GPU, with temperature limits and automatic stop.
6. **Stage 6, reports and packaging:** snapshots, comparison between runs, a headless CLI mode and packaging for distributions.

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
- The install scripts are checked with `shellcheck -x packaging/*.sh` in CI.

## Run the app

To **open the window** on your host, you need these runtime libraries:

- A graphics driver that exposes **Vulkan** (`libvulkan`) or **OpenGL/EGL**. The app renders through `wgpu` (Vulkan), with OpenGL/EGL as a fallback.
- `libxkbcommon`, plus `libwayland-client` for Wayland, or the X11 libraries (`libX11`, `libxkbcommon-x11`) for X11.

The libraries are loaded at runtime, so the build itself does not need them.

> **Not yet validated:** this list comes from the dependency design (`eframe` uses `wgpu`, with an OpenGL/EGL fallback). It has not been tested on a real desktop session yet. The privileged helper's install and permission checks were tested in disposable Fedora and Ubuntu containers only; the password dialog has not been tested on a real desktop.

From the project directory, with Rust installed:

```sh
cargo run -p ui --release --locked            # real inventory
cargo run -p ui --release --locked -- --demo  # sample data
```

**Privileges:** the app itself should not run as `root`. Privileged reads go only through the helper described above.

## License

GPL-3.0-only. See [LICENSE](LICENSE).
