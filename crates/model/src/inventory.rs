//! Inventário estático de hardware e software.
//!
//! Todos os campos que dependem de uma fonte externa são [`Field`]: `None`
//! quando a fonte não existe, não é acessível sem privilégio ou falhou.

use crate::source::Field;
use serde::{Deserialize, Serialize};

/// Ficha técnica completa da máquina.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inventory {
    /// Um item por pacote (soquete) de CPU.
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
    /// Quantas instâncias desse cache existem no pacote.
    pub instances: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryInfo {
    pub total_bytes: Field<u64>,
    pub swap_total_bytes: Field<u64>,
    /// Módulos físicos (normalmente via DMI; vazio sem privilégio).
    pub modules: Vec<MemoryModule>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryModule {
    pub slot: Field<String>,
    pub size_bytes: Field<u64>,
    /// Tipo (ex.: `DDR5`).
    pub kind: Field<String>,
    /// Velocidade reportada em MT/s.
    pub speed_mts: Field<u32>,
    /// Velocidade configurada em MT/s.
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
    /// Nome do dispositivo no kernel (ex.: `nvme0n1`).
    pub name: String,
    pub kind: StorageKind,
    #[serde(default)]
    pub model: Field<String>,
    #[serde(default)]
    pub capacity_bytes: Field<u64>,
    #[serde(default)]
    pub rotational: Field<bool>,
    /// Link PCIe/SATA negociado (ex.: `PCIe 4.0 x4`).
    #[serde(default)]
    pub link: Field<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuInfo {
    pub vendor: Field<String>,
    pub model: Field<String>,
    pub driver: Field<String>,
    pub pci_slot: Field<String>,
    pub vram_bytes: Field<u64>,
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
    pub graphics_driver: Field<String>,
}
