//! PCI devices: names from the `pci.ids` database and link status.

use crate::sysroot::{SysRoot, parent, source};
use model::{Field, field};

const DATABASES: [&str; 3] = [
    "usr/share/hwdata/pci.ids",
    "usr/share/misc/pci.ids",
    "usr/share/pci.ids",
];

/// The `pci.ids` text database, loaded once per provider run.
pub(crate) struct PciIds(Option<String>);

impl PciIds {
    pub(crate) fn load(root: &SysRoot) -> Self {
        Self(DATABASES.iter().find_map(|path| root.text(path)))
    }

    /// Vendor and device names for the numeric ids, when known.
    fn lookup(&self, vendor: u16, device: u16) -> (Option<&str>, Option<&str>) {
        let Some(text) = &self.0 else {
            return (None, None);
        };
        let vendor = format!("{vendor:04x}  ");
        let device = format!("\t{device:04x}  ");
        let mut lines = text.lines();
        let Some(vendor_name) = lines.find_map(|l| l.strip_prefix(&vendor)) else {
            return (None, None);
        };
        // Devices of this vendor are the indented lines that follow it.
        let device_name = lines
            .take_while(|l| l.starts_with('\t') || l.starts_with('#') || l.is_empty())
            .find_map(|l| l.strip_prefix(&device));
        (Some(vendor_name), device_name)
    }
}

/// Numeric ids of the PCI device directory `dir`.
fn ids(root: &SysRoot, dir: &str) -> Option<(u16, u16)> {
    let hex = |name: &str| {
        let text = root.text(&format!("{dir}/{name}"))?;
        u16::from_str_radix(text.strip_prefix("0x")?, 16).ok()
    };
    Some((hex("vendor")?, hex("device")?))
}

/// Well-known vendors, for systems without `pci.ids`.
fn short_vendor(id: u16) -> Option<&'static str> {
    Some(match id {
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        0x10de => "NVIDIA",
        0x10ec => "Realtek",
        0x14e4 => "Broadcom",
        0x144d => "Samsung",
        0x1af4 => "Red Hat (virtio)",
        0x15ad => "VMware",
        0x1234 => "QEMU",
        _ => return None,
    })
}

/// Vendor name, falling back to the hexadecimal id.
pub(crate) fn vendor_name(root: &SysRoot, db: &PciIds, dir: &str) -> Field<String> {
    let Some((vendor, device)) = ids(root, dir) else {
        return Field::Absent;
    };
    let name = db
        .lookup(vendor, device)
        .0
        .or_else(|| short_vendor(vendor))
        .map_or_else(|| format!("vendor 0x{vendor:04x}"), str::to_owned);
    field(name, source(&format!("{dir}/vendor")))
}

/// Device name, falling back to the hexadecimal id.
pub(crate) fn device_name(root: &SysRoot, db: &PciIds, dir: &str) -> Field<String> {
    let Some((vendor, device)) = ids(root, dir) else {
        return Field::Absent;
    };
    let name = db
        .lookup(vendor, device)
        .1
        .map_or_else(|| format!("device 0x{device:04x}"), str::to_owned);
    field(name, source(&format!("{dir}/device")))
}

/// `Vendor Device` in one string.
pub(crate) fn full_name(root: &SysRoot, db: &PciIds, dir: &str) -> Field<String> {
    let vendor = vendor_name(root, db, dir);
    let device = device_name(root, db, dir);
    match (vendor.value(), device.value()) {
        (Some(v), Some(d)) => field(format!("{v} {d}"), source(dir)),
        _ => Field::Absent,
    }
}

/// `true` for a `dddd:bb:dd.f` directory name.
pub(crate) fn is_address(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 12
        && bytes[bytes.len() - 2] == b'.'
        && bytes[bytes.len() - 5] == b':'
        && bytes[bytes.len() - 8] == b':'
}

/// Closest PCI device directory at or above the resolved path `path`.
pub(crate) fn ancestor<'a>(root: &SysRoot, path: &'a str) -> Option<&'a str> {
    let mut current = Some(path);
    while let Some(dir) = current {
        let name = dir.rsplit('/').next().unwrap_or(dir);
        if is_address(name) && root.exists(&format!("{dir}/vendor")) {
            return Some(dir);
        }
        current = parent(dir);
    }
    None
}

/// Negotiated link, plus the device maximum when it differs.
pub(crate) fn link(root: &SysRoot, dir: &str) -> Field<String> {
    let read = |speed: &str, width: &str| {
        let speed = root.text(&format!("{dir}/{speed}"))?;
        let generation = match speed.split_whitespace().next()? {
            "2.5" => "1.0",
            "5" | "5.0" => "2.0",
            "8" | "8.0" => "3.0",
            "16" | "16.0" => "4.0",
            "32" | "32.0" => "5.0",
            "64" | "64.0" => "6.0",
            _ => return None,
        };
        let width: u32 = root.text(&format!("{dir}/{width}"))?.parse().ok()?;
        (width > 0).then(|| format!("PCIe {generation} x{width}"))
    };
    let Some(current) = read("current_link_speed", "current_link_width") else {
        return Field::Absent;
    };
    let text = match read("max_link_speed", "max_link_width") {
        Some(max) if max != current => format!("{current} (max {max})"),
        _ => current,
    };
    field(text, source(&format!("{dir}/current_link_speed")))
}
