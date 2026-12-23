//! Turns the inventory into key/value rows (the "spec sheet").

use crate::nav::Section;
use model::inventory::{CacheKind, DisplayServer, MemoryModule, StorageKind};
use model::{DataSource, Field, Inventory, SourceKind};

/// Rows that other screens look up, independently of their labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    CpuModel,
    CpuCores,
    CpuThreads,
    MemoryTotal,
    BoardModel,
    GpuModel,
    Distribution,
    Kernel,
}

/// Spec sheet row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub section: Section,
    pub id: Option<Key>,
    pub key: String,
    pub value: String,
    /// Human-readable origin; `None` when the value is unavailable.
    pub source: Option<String>,
}

const UNAVAILABLE: &str = "unavailable";
pub const RESTRICTED: &str = "Requires elevated privileges";

struct Builder {
    entries: Vec<Entry>,
}

impl Builder {
    fn push<T>(
        &mut self,
        section: Section,
        key: impl Into<String>,
        field: &Field<T>,
        fmt: impl Fn(&T) -> String,
    ) -> &mut Self {
        let (value, source) = match field {
            Field::Present(sourced) => (fmt(&sourced.value), Some(source_label(&sourced.source))),
            Field::Restricted { restricted } => {
                (RESTRICTED.to_owned(), Some(source_label(restricted)))
            }
            Field::Absent => (UNAVAILABLE.to_owned(), None),
        };
        self.entries.push(Entry {
            section,
            id: None,
            key: key.into(),
            value,
            source,
        });
        self
    }

    /// Identifies the row that was just pushed.
    fn id(&mut self, id: Key) {
        if let Some(entry) = self.entries.last_mut() {
            entry.id = Some(id);
        }
    }
}

pub(crate) fn source_label(source: &DataSource) -> String {
    let kind = match source.kind {
        SourceKind::Sysfs => "sysfs",
        SourceKind::Procfs => "procfs",
        SourceKind::Hwmon => "hwmon",
        SourceKind::Dmi => "DMI",
        SourceKind::Ioctl => "ioctl",
        SourceKind::VendorLibrary => "vendor library",
        SourceKind::Command => "command",
        SourceKind::File => "file",
        SourceKind::Environment => "environment",
        SourceKind::Mock => "SAMPLE (mock)",
    };
    match &source.locator {
        Some(locator) => format!("{kind}: {locator}"),
        None => kind.to_owned(),
    }
}

fn number<T: ToString>(value: &T) -> String {
    value.to_string()
}

fn mhz(value: &f64) -> String {
    format!("{value:.0} MHz")
}

/// Formats bytes in binary units (KiB, MiB, GiB, TiB).
pub fn bytes(value: &u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = *value as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

/// The slot name, with the bank when another module has the same slot, and a
/// number when slot and bank both repeat.
fn module_name(all: &[MemoryModule], i: usize, module: &MemoryModule) -> String {
    let Some(slot) = module.slot.value() else {
        return format!("Module {i}");
    };
    if all.iter().filter(|m| m.slot.value() == Some(slot)).count() < 2 {
        return slot.clone();
    }
    let bank = module.bank.value();
    let name = match bank {
        Some(bank) => format!("{slot} ({bank})"),
        None => slot.clone(),
    };
    let twin = |m: &&MemoryModule| m.slot.value() == Some(slot) && m.bank.value() == bank;
    if all.iter().filter(twin).count() < 2 {
        return name;
    }
    format!("{name} #{}", all[..=i].iter().filter(twin).count())
}

fn yes_no(value: &bool) -> String {
    if *value { "yes" } else { "no" }.to_owned()
}

/// Builds the spec sheet from the inventory.
pub fn inventory_entries(inv: &Inventory) -> Vec<Entry> {
    let mut b = Builder {
        entries: Vec::new(),
    };

    for (i, cpu) in inv.cpus.iter().enumerate() {
        let p = if inv.cpus.len() > 1 {
            format!("Package {i} · ")
        } else {
            String::new()
        };
        b.push(
            Section::Cpu,
            format!("{p}Vendor"),
            &cpu.vendor,
            String::clone,
        );
        b.push(
            Section::Cpu,
            format!("{p}Model"),
            &cpu.model_name,
            String::clone,
        )
        .id(Key::CpuModel);
        b.push(
            Section::Cpu,
            format!("{p}Physical cores"),
            &cpu.physical_cores,
            number,
        )
        .id(Key::CpuCores);
        b.push(
            Section::Cpu,
            format!("{p}Logical threads"),
            &cpu.logical_cores,
            number,
        )
        .id(Key::CpuThreads);
        // Only hybrid CPUs have these; skip the rows elsewhere.
        if cpu.performance_cores.is_present() || cpu.efficiency_cores.is_present() {
            b.push(
                Section::Cpu,
                format!("{p}Performance cores"),
                &cpu.performance_cores,
                number,
            );
            b.push(
                Section::Cpu,
                format!("{p}Efficiency cores"),
                &cpu.efficiency_cores,
                number,
            );
        }
        b.push(Section::Cpu, format!("{p}Base clock"), &cpu.base_mhz, mhz);
        b.push(Section::Cpu, format!("{p}Max clock"), &cpu.max_mhz, mhz);
        for cache in &cpu.caches {
            let kind = match cache.kind {
                CacheKind::Data => "data",
                CacheKind::Instruction => "instruction",
                CacheKind::Unified => "unified",
            };
            b.entries.push(Entry {
                section: Section::Cpu,
                id: None,
                key: format!("{p}Cache L{} ({kind})", cache.level),
                value: format!("{} KiB × {}", cache.size_kib, cache.instances),
                source: None,
            });
        }
        b.push(
            Section::Cpu,
            format!("{p}Governor"),
            &cpu.governor,
            String::clone,
        );
        b.push(
            Section::Cpu,
            format!("{p}EPP"),
            &cpu.energy_perf_preference,
            String::clone,
        );
        b.push(Section::Cpu, format!("{p}Flags"), &cpu.flags, |f| {
            f.join(" ")
        });
    }

    if let Some(mem) = &inv.memory {
        b.push(Section::Memory, "Total", &mem.total_bytes, bytes)
            .id(Key::MemoryTotal);
        b.push(Section::Memory, "Swap", &mem.swap_total_bytes, bytes);
        for (i, module) in mem.modules.iter().enumerate() {
            let slot = module_name(&mem.modules, i, module);
            b.push(
                Section::Memory,
                format!("{slot} · Size"),
                &module.size_bytes,
                bytes,
            );
            b.push(
                Section::Memory,
                format!("{slot} · Type"),
                &module.kind,
                String::clone,
            );
            b.push(
                Section::Memory,
                format!("{slot} · Speed"),
                &module.speed_mts,
                |v| format!("{v} MT/s"),
            );
            b.push(
                Section::Memory,
                format!("{slot} · Configured speed"),
                &module.configured_speed_mts,
                |v| format!("{v} MT/s"),
            );
            b.push(
                Section::Memory,
                format!("{slot} · Manufacturer"),
                &module.manufacturer,
                String::clone,
            );
            b.push(
                Section::Memory,
                format!("{slot} · Part number"),
                &module.part_number,
                String::clone,
            );
        }
    }

    if let Some(source) = inv
        .memory
        .as_ref()
        .and_then(|m| m.modules_restriction.as_ref())
    {
        let denied: Field<()> = Field::restricted(source.clone());
        b.push(Section::Memory, "Modules (slots, speed)", &denied, |_| {
            String::new()
        });
    }

    if let Some(board) = &inv.board {
        b.push(
            Section::Board,
            "System vendor",
            &board.system_vendor,
            String::clone,
        );
        b.push(
            Section::Board,
            "Product",
            &board.product_name,
            String::clone,
        );
        b.push(
            Section::Board,
            "Board vendor",
            &board.board_vendor,
            String::clone,
        );
        b.push(
            Section::Board,
            "Board model",
            &board.board_name,
            String::clone,
        )
        .id(Key::BoardModel);
        b.push(
            Section::Board,
            "BIOS · Vendor",
            &board.bios_vendor,
            String::clone,
        );
        b.push(
            Section::Board,
            "BIOS · Version",
            &board.bios_version,
            String::clone,
        );
        b.push(
            Section::Board,
            "BIOS · Date",
            &board.bios_date,
            String::clone,
        );
        b.push(
            Section::Board,
            "System serial",
            &board.system_serial,
            String::clone,
        );
        b.push(
            Section::Board,
            "Board serial",
            &board.board_serial,
            String::clone,
        );
        b.push(
            Section::Board,
            "Chassis serial",
            &board.chassis_serial,
            String::clone,
        );
    }

    for disk in &inv.storage {
        let kind = match disk.kind {
            StorageKind::Nvme => "NVMe",
            StorageKind::Sata => "SATA",
            StorageKind::Usb => "USB",
            StorageKind::Virtual => "virtual",
            StorageKind::Other => "other",
        };
        let n = &disk.name;
        b.entries.push(Entry {
            section: Section::Storage,
            id: None,
            key: format!("{n} · Type"),
            value: kind.to_owned(),
            source: None,
        });
        b.push(
            Section::Storage,
            format!("{n} · Model"),
            &disk.model,
            String::clone,
        );
        b.push(
            Section::Storage,
            format!("{n} · Capacity"),
            &disk.capacity_bytes,
            bytes,
        );
        b.push(
            Section::Storage,
            format!("{n} · Rotational"),
            &disk.rotational,
            yes_no,
        );
        b.push(
            Section::Storage,
            format!("{n} · Link"),
            &disk.link,
            String::clone,
        );
        b.push(
            Section::Storage,
            format!("{n} · Controller"),
            &disk.controller,
            String::clone,
        );
    }

    for (i, gpu) in inv.gpus.iter().enumerate() {
        let p = format!("GPU {i} · ");
        b.push(
            Section::Gpu,
            format!("{p}Vendor"),
            &gpu.vendor,
            String::clone,
        );
        b.push(Section::Gpu, format!("{p}Model"), &gpu.model, String::clone)
            .id(Key::GpuModel);
        b.push(
            Section::Gpu,
            format!("{p}Driver"),
            &gpu.driver,
            String::clone,
        );
        b.push(
            Section::Gpu,
            format!("{p}PCI slot"),
            &gpu.pci_slot,
            String::clone,
        );
        b.push(Section::Gpu, format!("{p}VRAM"), &gpu.vram_bytes, bytes);
        b.push(Section::Gpu, format!("{p}Link"), &gpu.link, String::clone);
    }

    for nic in &inv.network {
        let n = &nic.name;
        b.push(
            Section::Network,
            format!("{n} · Model"),
            &nic.model,
            String::clone,
        );
        b.push(
            Section::Network,
            format!("{n} · MAC"),
            &nic.mac,
            String::clone,
        );
        b.push(
            Section::Network,
            format!("{n} · Driver"),
            &nic.driver,
            String::clone,
        );
        b.push(
            Section::Network,
            format!("{n} · Speed"),
            &nic.link_speed_mbps,
            |v| format!("{v} Mb/s"),
        );
        b.push(
            Section::Network,
            format!("{n} · Wireless"),
            &nic.is_wireless,
            yes_no,
        );
    }

    if let Some(os) = &inv.os {
        b.push(Section::Os, "Distribution", &os.distro_name, String::clone)
            .id(Key::Distribution);
        b.push(Section::Os, "Version", &os.distro_version, String::clone);
        b.push(Section::Os, "Kernel", &os.kernel_release, String::clone)
            .id(Key::Kernel);
        b.push(Section::Os, "Init", &os.init_system, String::clone);
        b.push(Section::Os, "Display server", &os.display_server, |d| {
            match d {
                DisplayServer::Wayland => "Wayland",
                DisplayServer::X11 => "X11",
                DisplayServer::None => "none",
            }
            .to_owned()
        });
        b.push(
            Section::Os,
            "Graphics driver",
            &os.graphics_driver,
            String::clone,
        );
        b.push(Section::Os, "Mesa", &os.mesa_version, String::clone);
        b.push(Section::Os, "Desktop", &os.desktop, String::clone);
    }

    b.entries
}

/// Value of the rows tagged `id`; several devices are joined.
pub fn lookup(entries: &[Entry], id: Key) -> String {
    let values: Vec<&str> = entries
        .iter()
        .filter(|e| e.id == Some(id))
        .map(|e| e.value.as_str())
        .collect();
    if values.is_empty() {
        UNAVAILABLE.to_owned()
    } else {
        values.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_values_are_found_by_key() {
        let mut inventory = crate::mock::inventory();
        inventory.gpus.push(inventory.gpus[0].clone());
        let entries = inventory_entries(&inventory);
        assert_eq!(lookup(&entries, Key::MemoryTotal), "32.0 GiB");
        assert_eq!(lookup(&entries, Key::BoardModel), "EX-B650 (mock)");
        assert_eq!(
            lookup(&entries, Key::GpuModel),
            "ExampleGPU 7700 (mock), ExampleGPU 7700 (mock)"
        );
        assert_eq!(lookup(&[], Key::Kernel), UNAVAILABLE);
    }

    #[test]
    fn formats_bytes() {
        assert_eq!(bytes(&512), "512 B");
        assert_eq!(bytes(&(16 * 1024 * 1024 * 1024)), "16.0 GiB");
    }

    #[test]
    fn mock_entries_are_flagged_and_missing_fields_shown() {
        let entries = inventory_entries(&crate::mock::inventory());
        assert!(
            entries
                .iter()
                .filter_map(|e| e.source.as_deref())
                .all(|s| s.contains("mock"))
        );
        let bios_date = entries.iter().find(|e| e.key == "BIOS · Date").unwrap();
        assert_eq!(bios_date.value, UNAVAILABLE);
        assert!(bios_date.source.is_none());
    }
}

#[cfg(test)]
mod module_names {
    use super::*;

    #[test]
    fn repeated_slot_names_are_told_apart() {
        let text = |t: &str| model::field(t.to_owned(), DataSource::mock());
        let module = |slot: &str, bank: Field<String>| MemoryModule {
            slot: text(slot),
            bank,
            ..Default::default()
        };
        let all = [
            module("DIMM 0", text("CHANNEL A")),
            module("DIMM 0", text("CHANNEL B")),
            module("DIMM 1", text("CHANNEL A")),
            module("DIMM 2", Field::Absent),
            module("DIMM 2", Field::Absent),
            module("DIMM 3", text("BANK 0")),
            module("DIMM 3", text("BANK 0")),
        ];
        let names: Vec<_> = (0..all.len())
            .map(|i| module_name(&all, i, &all[i]))
            .collect();
        assert_eq!(
            names,
            [
                "DIMM 0 (CHANNEL A)",
                "DIMM 0 (CHANNEL B)",
                "DIMM 1",
                "DIMM 2 #1",
                "DIMM 2 #2",
                "DIMM 3 (BANK 0) #1",
                "DIMM 3 (BANK 0) #2"
            ]
        );
    }
}
