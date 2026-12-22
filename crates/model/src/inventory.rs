//! Static hardware and software inventory.
//!
//! Every field that depends on an external source is a [`Field`], which tells
//! apart a missing value from one that needs elevated privileges.

use crate::source::{DataSource, Field};
use serde::{Deserialize, Serialize};

/// Complete hardware/software spec sheet of the machine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inventory {
    /// One entry per CPU package (socket).
    pub cpus: Vec<CpuInfo>,
    pub memory: Option<MemoryInfo>,
    pub board: Option<BoardInfo>,
    pub storage: Vec<StorageDevice>,
    pub gpus: Vec<GpuInfo>,
    pub network: Vec<NetworkInterface>,
    pub os: Option<OsInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CpuInfo {
    pub vendor: Field<String>,
    pub model_name: Field<String>,
    pub physical_cores: Field<u32>,
    pub logical_cores: Field<u32>,
    /// Performance cores of a hybrid CPU; absent on uniform ones.
    pub performance_cores: Field<u32>,
    /// Efficiency cores of a hybrid CPU; absent on uniform ones.
    pub efficiency_cores: Field<u32>,
    pub base_mhz: Field<f64>,
    pub max_mhz: Field<f64>,
    pub caches: Vec<CpuCache>,
    pub flags: Field<Vec<String>>,
    pub governor: Field<String>,
    pub energy_perf_preference: Field<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheKind {
    Data,
    Instruction,
    Unified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuCache {
    pub level: u8,
    pub kind: CacheKind,
    pub size_kib: u64,
    /// How many instances of this cache exist in the package.
    pub instances: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryInfo {
    pub total_bytes: Field<u64>,
    pub swap_total_bytes: Field<u64>,
    /// Physical modules (usually via DMI; empty without privileges).
    pub modules: Vec<MemoryModule>,
    /// Set when `modules` is empty because reading the source was denied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modules_restriction: Option<DataSource>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryModule {
    pub slot: Field<String>,
    /// Bank locator, which tells apart slots that share a name.
    pub bank: Field<String>,
    pub size_bytes: Field<u64>,
    /// Type (e.g. `DDR5`).
    pub kind: Field<String>,
    /// Reported speed in MT/s.
    pub speed_mts: Field<u32>,
    /// Configured speed in MT/s.
    pub configured_speed_mts: Field<u32>,
    pub manufacturer: Field<String>,
    pub part_number: Field<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardInfo {
    pub system_vendor: Field<String>,
    pub product_name: Field<String>,
    pub board_vendor: Field<String>,
    pub board_name: Field<String>,
    pub bios_vendor: Field<String>,
    pub bios_version: Field<String>,
    pub bios_date: Field<String>,
    /// Serial numbers identify the machine: redact before sharing a report.
    pub system_serial: Field<String>,
    pub board_serial: Field<String>,
    pub chassis_serial: Field<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    Nvme,
    Sata,
    Usb,
    Virtual,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageDevice {
    /// Kernel device name (e.g. `nvme0n1`).
    pub name: String,
    pub kind: StorageKind,
    #[serde(default)]
    pub model: Field<String>,
    #[serde(default)]
    pub capacity_bytes: Field<u64>,
    #[serde(default)]
    pub rotational: Field<bool>,
    /// Negotiated PCIe/SATA link (e.g. `PCIe 4.0 x4`).
    #[serde(default)]
    pub link: Field<String>,
    /// Controller the device hangs off (e.g. the SATA controller name).
    #[serde(default)]
    pub controller: Field<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuInfo {
    pub vendor: Field<String>,
    pub model: Field<String>,
    pub driver: Field<String>,
    pub pci_slot: Field<String>,
    pub vram_bytes: Field<u64>,
    /// PCIe link (e.g. `PCIe 4.0 x16`).
    pub link: Field<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkInterface {
    pub name: String,
    #[serde(default)]
    pub mac: Field<String>,
    #[serde(default)]
    pub driver: Field<String>,
    #[serde(default)]
    pub link_speed_mbps: Field<u32>,
    #[serde(default)]
    pub is_wireless: Field<bool>,
    #[serde(default)]
    pub model: Field<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayServer {
    Wayland,
    X11,
    None,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OsInfo {
    pub kernel_release: Field<String>,
    pub distro_name: Field<String>,
    pub distro_version: Field<String>,
    pub init_system: Field<String>,
    pub display_server: Field<DisplayServer>,
    /// Kernel graphics driver(s), with version for proprietary ones.
    pub graphics_driver: Field<String>,
    /// Installed Mesa userspace version.
    pub mesa_version: Field<String>,
    /// Desktop environment (e.g. `KDE`).
    pub desktop: Field<String>,
}
