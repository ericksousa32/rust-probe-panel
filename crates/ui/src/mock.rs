//! SAMPLE data for the start screen until real collection exists (stage 2).
//! Every origin is `SourceKind::Mock` and the UI shows a warning banner.

use model::inventory::{
    BoardInfo, CacheKind, CpuCache, CpuInfo, DisplayServer, GpuInfo, MemoryInfo, MemoryModule,
    NetworkInterface, OsInfo, StorageDevice, StorageKind,
};
use model::{DataSource, Field, Inventory, field};

fn m<T>(value: T) -> Field<T> {
    field(value, DataSource::mock())
}

const GIB: u64 = 1024 * 1024 * 1024;

/// Fictional inventory, clearly marked as mock.
pub fn inventory() -> Inventory {
    let dimm = |slot: &str| MemoryModule {
        slot: m(slot.to_owned()),
        size_bytes: m(16 * GIB),
        kind: m("DDR5".to_owned()),
        speed_mts: m(6000),
        configured_speed_mts: m(6000),
        manufacturer: m("Example Memory Co.".to_owned()),
        part_number: m("EX-DDR5-6000".to_owned()),
    };
    Inventory {
        cpus: vec![CpuInfo {
            vendor: m("ExampleChip".to_owned()),
            model_name: m("ExampleChip X8 (mock)".to_owned()),
            physical_cores: m(8),
            logical_cores: m(16),
            performance_cores: Field::Absent,
            efficiency_cores: Field::Absent,
            base_mhz: m(3800.0),
            max_mhz: m(5200.0),
            caches: vec![
                CpuCache {
                    level: 1,
                    kind: CacheKind::Data,
                    size_kib: 32,
                    instances: 8,
                },
                CpuCache {
                    level: 2,
                    kind: CacheKind::Unified,
                    size_kib: 1024,
                    instances: 8,
                },
                CpuCache {
                    level: 3,
                    kind: CacheKind::Unified,
                    size_kib: 32768,
                    instances: 1,
                },
            ],
            flags: m(vec!["sse4_2".into(), "avx2".into(), "avx512f".into()]),
            governor: m("powersave".to_owned()),
            energy_perf_preference: Field::Absent,
        }],
        memory: Some(MemoryInfo {
            total_bytes: m(32 * GIB),
            swap_total_bytes: m(8 * GIB),
            modules: vec![dimm("DIMM A2"), dimm("DIMM B2")],
            modules_restriction: None,
        }),
        board: Some(BoardInfo {
            system_vendor: m("Example Systems".to_owned()),
            product_name: m("Example Desktop".to_owned()),
            board_vendor: m("Example Boards".to_owned()),
            board_name: m("EX-B650 (mock)".to_owned()),
            bios_vendor: m("Example BIOS".to_owned()),
            bios_version: m("1.23".to_owned()),
            bios_date: Field::Absent,
            system_serial: Field::restricted(DataSource::mock()),
            board_serial: Field::restricted(DataSource::mock()),
            chassis_serial: Field::Absent,
        }),
        storage: vec![StorageDevice {
            name: "nvme0n1".to_owned(),
            kind: StorageKind::Nvme,
            model: m("Example NVMe SSD".to_owned()),
            capacity_bytes: m(1000 * 1000 * 1000 * 1000),
            rotational: m(false),
            link: m("PCIe 4.0 x4".to_owned()),
            controller: m("Example NVMe controller".to_owned()),
        }],
        gpus: vec![GpuInfo {
            vendor: m("ExampleGPU".to_owned()),
            model: m("ExampleGPU 7700 (mock)".to_owned()),
            driver: m("example-drm".to_owned()),
            pci_slot: m("0000:03:00.0".to_owned()),
            vram_bytes: m(12 * GIB),
            link: m("PCIe 5.0 x16".to_owned()),
        }],
        network: vec![NetworkInterface {
            name: "enp5s0".to_owned(),
            mac: m("00:00:5e:00:53:01".to_owned()),
            driver: m("example-net".to_owned()),
            link_speed_mbps: m(2500),
            is_wireless: m(false),
            model: m("Example 2.5GbE".to_owned()),
        }],
        os: Some(OsInfo {
            kernel_release: m("6.0.0-example".to_owned()),
            distro_name: m("Example Distro".to_owned()),
            distro_version: m("1.0".to_owned()),
            init_system: m("systemd".to_owned()),
            display_server: m(DisplayServer::Wayland),
            graphics_driver: m("example-drm".to_owned()),
            mesa_version: m("0.0.0-example".to_owned()),
            desktop: m("ExampleDE".to_owned()),
        }),
    }
}
