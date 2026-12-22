//! Operating system, session and graphics stack.

use crate::gpu;
use crate::sysroot::{SysRoot, non_empty, source};
use crate::{InventoryError, InventoryProvider, InventorySection, io_error};
use model::inventory::{DisplayServer, OsInfo};
use model::{DataSource, Field, Inventory, SourceKind, field};
use std::collections::BTreeSet;
use std::io::ErrorKind;

const OSRELEASE: &str = "proc/sys/kernel/osrelease";
const LIBRARY_DIRS: [&str; 4] = [
    "usr/lib64",
    "usr/lib",
    "usr/lib/x86_64-linux-gnu",
    "usr/lib/aarch64-linux-gnu",
];

/// Session environment variables, captured so tests can supply their own.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub session_type: Option<String>,
    pub wayland_display: Option<String>,
    pub x11_display: Option<String>,
    pub desktop: Option<String>,
}

impl Session {
    /// Variables of the current process.
    pub fn from_env() -> Self {
        let var = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        Self {
            session_type: var("XDG_SESSION_TYPE"),
            wayland_display: var("WAYLAND_DISPLAY"),
            x11_display: var("DISPLAY"),
            desktop: var("XDG_CURRENT_DESKTOP"),
        }
    }

    fn display_server(&self) -> Field<DisplayServer> {
        let kind = self.session_type.as_deref();
        // XWayland also sets DISPLAY, so Wayland is checked first.
        let (server, variable) = if kind == Some("wayland") {
            (DisplayServer::Wayland, "XDG_SESSION_TYPE")
        } else if self.wayland_display.is_some() {
            (DisplayServer::Wayland, "WAYLAND_DISPLAY")
        } else if kind == Some("x11") {
            (DisplayServer::X11, "XDG_SESSION_TYPE")
        } else if self.x11_display.is_some() {
            (DisplayServer::X11, "DISPLAY")
        } else {
            (DisplayServer::None, "XDG_SESSION_TYPE")
        };
        field(server, environment(variable))
    }
}

fn environment(variable: &str) -> DataSource {
    DataSource::new(SourceKind::Environment, variable)
}

/// Reads kernel, distribution, init, session and graphics driver data.
pub struct OsProvider {
    root: SysRoot,
    session: Session,
}

/// Value of `KEY=value` in os-release, without quotes and escapes.
fn os_release_value(text: &str, key: &str) -> Option<String> {
    let raw = text
        .lines()
        .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))?
        .trim();
    let quoted = |q: char| raw.strip_prefix(q)?.strip_suffix(q);
    // Inside single quotes every character is literal, backslashes included.
    if let Some(literal) = quoted('\'') {
        return non_empty(literal);
    }
    let unquoted = quoted('"').unwrap_or(raw);
    let mut value = String::new();
    let mut chars = unquoted.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => value.extend(chars.next()),
            c => value.push(c),
        }
    }
    non_empty(&value)
}

/// `26.3.2` from `libgallium-26.3.2.so`.
fn mesa_version(library: &str) -> Option<String> {
    let rest = library.strip_prefix("libgallium-")?;
    let version: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    non_empty(version.trim_end_matches('.'))
}

impl OsProvider {
    pub fn new(root: SysRoot, session: Session) -> Self {
        Self { root, session }
    }

    fn mesa(&self, failure: &mut Option<InventoryError>) -> Field<String> {
        for dir in LIBRARY_DIRS {
            for name in self.root.list_or_note(dir, failure) {
                if let Some(version) = mesa_version(&name) {
                    return field(version, source(&format!("{dir}/{name}")));
                }
            }
        }
        Field::Absent
    }

    fn graphics_driver(&self) -> Field<String> {
        // Listing failures are reported by the GPU provider.
        let drivers: BTreeSet<String> = gpu::adapters(&self.root, &mut None)
            .iter()
            .filter_map(|dir| self.root.link_name(&format!("{dir}/driver")))
            .collect();
        if drivers.is_empty() {
            return Field::Absent;
        }
        let described: Vec<String> = drivers
            .into_iter()
            .map(|driver| {
                // Only the out-of-tree NVIDIA module publishes its version.
                match self.root.text("sys/module/nvidia/version") {
                    Some(version) if driver == "nvidia" => format!("nvidia {version}"),
                    _ => driver,
                }
            })
            .collect();
        field(described.join(", "), source("sys/bus/pci/devices"))
    }
}

impl InventoryProvider for OsProvider {
    fn name(&self) -> &str {
        "os"
    }

    fn sections(&self) -> &[InventorySection] {
        &[InventorySection::Os]
    }

    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
        let release_path = if self.root.exists("etc/os-release") {
            "etc/os-release"
        } else {
            "usr/lib/os-release"
        };
        let mut failure = None;
        let release = self.root.read(release_path).unwrap_or_else(|e| {
            if e.kind() != ErrorKind::NotFound {
                failure = Some(io_error(release_path, e));
            }
            String::new()
        });
        let release_field = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| os_release_value(&release, key))
                .map_or(Field::Absent, |v| field(v, source(release_path)))
        };

        inventory.os = Some(OsInfo {
            kernel_release: self.root.string(OSRELEASE),
            distro_name: release_field(&["PRETTY_NAME", "NAME"]),
            distro_version: release_field(&["VERSION_ID", "BUILD_ID"]),
            init_system: self.root.string("proc/1/comm"),
            display_server: self.session.display_server(),
            graphics_driver: self.graphics_driver(),
            mesa_version: self.mesa(&mut failure),
            desktop: self.session.desktop.clone().map_or(Field::Absent, |d| {
                field(d, environment("XDG_CURRENT_DESKTOP"))
            }),
        });

        match self.root.read(OSRELEASE) {
            Err(e) => Err(io_error(OSRELEASE, e)),
            Ok(_) => failure.map_or(Ok(()), Err),
        }
    }
}
