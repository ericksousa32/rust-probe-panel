//! Conversão do inventário em linhas chave-valor ("ficha técnica").

use crate::nav::Section;
use model::inventory::{CacheKind, DisplayServer, StorageKind};
use model::{Field, Inventory, SourceKind};

/// Linha da ficha técnica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub section: Section,
    pub key: String,
    pub value: String,
    /// Origem legível; `None` quando o dado está indisponível.
    pub source: Option<String>,
}

const UNAVAILABLE: &str = "indisponível";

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
    ) {
        let (value, source) = match field {
            Some(sourced) => (
                fmt(&sourced.value),
                Some(source_label(
                    sourced.source.kind,
                    sourced.source.locator.as_deref(),
                )),
            ),
            None => (UNAVAILABLE.to_owned(), None),
        };
        self.entries.push(Entry {
            section,
            key: key.into(),
            value,
            source,
        });
    }
}

fn source_label(kind: SourceKind, locator: Option<&str>) -> String {
    let kind = match kind {
        SourceKind::Sysfs => "sysfs",
        SourceKind::Procfs => "procfs",
        SourceKind::Hwmon => "hwmon",
        SourceKind::Dmi => "DMI",
        SourceKind::Ioctl => "ioctl",
        SourceKind::VendorLibrary => "biblioteca do fabricante",
        SourceKind::Command => "comando",
        SourceKind::Mock => "EXEMPLO (mock)",
    };
    match locator {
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

/// Formata bytes em unidades binárias (KiB, MiB, GiB, TiB).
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

fn yes_no(value: &bool) -> String {
    if *value { "sim" } else { "não" }.to_owned()
}

/// Gera a ficha técnica a partir do inventário.
pub fn inventory_entries(inv: &Inventory) -> Vec<Entry> {
    let mut b = Builder {
        entries: Vec::new(),
    };

    for (i, cpu) in inv.cpus.iter().enumerate() {
        let p = if inv.cpus.len() > 1 {
            format!("Pacote {i} · ")
        } else {
            String::new()
        };
        b.push(
            Section::Cpu,
            format!("{p}Fabricante"),
            &cpu.vendor,
            String::clone,
        );
        b.push(
            Section::Cpu,
            format!("{p}Modelo"),
            &cpu.model_name,
            String::clone,
        );
        b.push(
            Section::Cpu,
            format!("{p}Núcleos físicos"),
            &cpu.physical_cores,
            number,
        );
        b.push(
            Section::Cpu,
            format!("{p}Threads lógicas"),
            &cpu.logical_cores,
            number,
        );
        b.push(Section::Cpu, format!("{p}Clock base"), &cpu.base_mhz, mhz);
        b.push(Section::Cpu, format!("{p}Clock máximo"), &cpu.max_mhz, mhz);
        for cache in &cpu.caches {
            let kind = match cache.kind {
                CacheKind::Data => "dados",
                CacheKind::Instruction => "instruções",
                CacheKind::Unified => "unificado",
            };
            b.entries.push(Entry {
                section: Section::Cpu,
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
        b.push(Section::Memory, "Total", &mem.total_bytes, bytes);
        b.push(Section::Memory, "Swap", &mem.swap_total_bytes, bytes);
        for (i, module) in mem.modules.iter().enumerate() {
            let slot = module
                .slot
                .as_ref()
                .map_or_else(|| format!("Módulo {i}"), |s| s.value.clone());
            b.push(
                Section::Memory,
                format!("{slot} · Tamanho"),
                &module.size_bytes,
                bytes,
            );
            b.push(
                Section::Memory,
                format!("{slot} · Tipo"),
                &module.kind,
                String::clone,
            );
            b.push(
                Section::Memory,
                format!("{slot} · Velocidade"),
                &module.speed_mts,
                |v| format!("{v} MT/s"),
            );
            b.push(
                Section::Memory,
                format!("{slot} · Fabricante"),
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

    if let Some(board) = &inv.board {
        b.push(
            Section::Board,
            "Fabricante do sistema",
            &board.system_vendor,
            String::clone,
        );
        b.push(
            Section::Board,
            "Produto",
            &board.product_name,
            String::clone,
        );
        b.push(
            Section::Board,
            "Fabricante da placa",
            &board.board_vendor,
            String::clone,
        );
        b.push(
            Section::Board,
            "Modelo da placa",
            &board.board_name,
            String::clone,
        );
        b.push(
            Section::Board,
            "BIOS · Fabricante",
            &board.bios_vendor,
            String::clone,
        );
        b.push(
            Section::Board,
            "BIOS · Versão",
            &board.bios_version,
            String::clone,
        );
        b.push(
            Section::Board,
            "BIOS · Data",
            &board.bios_date,
            String::clone,
        );
    }

    for disk in &inv.storage {
        let kind = match disk.kind {
            StorageKind::Nvme => "NVMe",
            StorageKind::Sata => "SATA",
            StorageKind::Usb => "USB",
            StorageKind::Virtual => "virtual",
            StorageKind::Other => "outro",
        };
        let n = &disk.name;
        b.entries.push(Entry {
            section: Section::Storage,
            key: format!("{n} · Tipo"),
            value: kind.to_owned(),
            source: None,
        });
        b.push(
            Section::Storage,
            format!("{n} · Modelo"),
            &disk.model,
            String::clone,
        );
        b.push(
            Section::Storage,
            format!("{n} · Capacidade"),
            &disk.capacity_bytes,
            bytes,
        );
        b.push(
            Section::Storage,
            format!("{n} · Rotacional"),
            &disk.rotational,
            yes_no,
        );
        b.push(
            Section::Storage,
            format!("{n} · Link"),
            &disk.link,
            String::clone,
        );
    }

    for (i, gpu) in inv.gpus.iter().enumerate() {
        let p = format!("GPU {i} · ");
        b.push(
            Section::Gpu,
            format!("{p}Fabricante"),
            &gpu.vendor,
            String::clone,
        );
        b.push(
            Section::Gpu,
            format!("{p}Modelo"),
            &gpu.model,
            String::clone,
        );
        b.push(
            Section::Gpu,
            format!("{p}Driver"),
            &gpu.driver,
            String::clone,
        );
        b.push(
            Section::Gpu,
            format!("{p}Slot PCI"),
            &gpu.pci_slot,
            String::clone,
        );
        b.push(Section::Gpu, format!("{p}VRAM"), &gpu.vram_bytes, bytes);
    }

    for nic in &inv.network {
        let n = &nic.name;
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
            format!("{n} · Velocidade"),
            &nic.link_speed_mbps,
            |v| format!("{v} Mb/s"),
        );
        b.push(
            Section::Network,
            format!("{n} · Sem fio"),
            &nic.is_wireless,
            yes_no,
        );
    }

    if let Some(os) = &inv.os {
        b.push(Section::Os, "Distribuição", &os.distro_name, String::clone);
        b.push(Section::Os, "Versão", &os.distro_version, String::clone);
        b.push(Section::Os, "Kernel", &os.kernel_release, String::clone);
        b.push(Section::Os, "Init", &os.init_system, String::clone);
        b.push(Section::Os, "Servidor gráfico", &os.display_server, |d| {
            match d {
                DisplayServer::Wayland => "Wayland",
                DisplayServer::X11 => "X11",
                DisplayServer::None => "nenhum",
            }
            .to_owned()
        });
        b.push(
            Section::Os,
            "Driver gráfico",
            &os.graphics_driver,
            String::clone,
        );
    }

    b.entries
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let bios_date = entries.iter().find(|e| e.key == "BIOS · Data").unwrap();
        assert_eq!(bios_date.value, UNAVAILABLE);
        assert!(bios_date.source.is_none());
    }
}
