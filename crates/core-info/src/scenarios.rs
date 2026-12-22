//! End-to-end collection over fixture trees.

use crate::Session;
use crate::fixtures::{Fixture, collect_from};
use model::Field;
use model::inventory::{CacheKind, DisplayServer, StorageKind};

const PCI_IDS: &str = "# comment\n\
1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\
\t7590  Navi 44 [Example]\n\
\t\t1849 5408  Subsystem line\n\
8086  Intel Corporation\n\
\t1521  Example Gigabit\n\
\t8d02  Example SATA AHCI\n\
C 01  Mass storage controller\n";

fn value<T: Clone + std::fmt::Debug>(field: &Field<T>) -> T {
    field.value().expect("present field").clone()
}

/// AMD desktop: SMT, NVMe, discrete GPU, DMI with root-only serials.
fn amd_desktop() -> Fixture {
    let f = Fixture::new();
    f.cpuinfo(4, "AuthenticAMD", "Example AMD 2-Core");
    for (id, core) in [(0, 0), (1, 1), (2, 0), (3, 1)] {
        f.cpu(id, 0, core);
        let own = format!("{core},{}", core + 2);
        f.cache(id, 0, (1, "Data", "32K", &own))
            .cache(id, 1, (1, "Instruction", "32K", &own))
            .cache(id, 2, (2, "Unified", "1024K", &own))
            .cache(id, 3, (3, "Unified", "32M", "0-3"));
        let dir = format!("sys/devices/system/cpu/cpu{id}");
        f.write(&format!("{dir}/cpufreq/cpuinfo_max_freq"), "5200000\n")
            .write(&format!("{dir}/cpufreq/scaling_governor"), "powersave")
            .write(
                &format!("{dir}/cpufreq/energy_performance_preference"),
                "performance",
            )
            .write(&format!("{dir}/acpi_cppc/nominal_freq"), "3800");
    }

    f.write(
        "proc/meminfo",
        "MemTotal:       32768000 kB\nSwapTotal:       8388604 kB\n",
    )
    .write("sys/firmware/dmi/tables/DMI", "");

    let dmi = "sys/class/dmi/id";
    for (name, text) in [
        ("sys_vendor", "Example Systems"),
        ("product_name", "To Be Filled By O.E.M."),
        ("board_vendor", "Example Boards"),
        ("board_name", "EX-B650"),
        ("bios_vendor", "Example BIOS"),
        ("bios_version", "1.23"),
        ("bios_date", "01/02/2026"),
        ("product_serial", "FIXTURE"),
        ("board_serial", "FIXTURE"),
    ] {
        f.write(&format!("{dmi}/{name}"), text);
    }

    f.write("usr/share/hwdata/pci.ids", PCI_IDS);

    let nvme = "sys/devices/pci0000:00/0000:00:01.1/0000:01:00.0";
    f.pci(nvme, "0x010802", "0x144d", "0xa80a")
        .write(&format!("{nvme}/current_link_speed"), "16.0 GT/s PCIe")
        .write(&format!("{nvme}/current_link_width"), "4")
        .write(&format!("{nvme}/max_link_speed"), "32.0 GT/s PCIe")
        .write(&format!("{nvme}/max_link_width"), "4");
    let ns = format!("{nvme}/nvme/nvme0/nvme0n1");
    f.write(&format!("{ns}/size"), "2000409264")
        .write(&format!("{ns}/queue/rotational"), "0")
        .write(&format!("{nvme}/nvme/nvme0/model"), "Example NVMe SSD   ")
        .link(&format!("{ns}/device"), &format!("{nvme}/nvme/nvme0"))
        .link("sys/class/block/nvme0n1", &ns)
        .write("sys/class/block/nvme0n1p1/partition", "1")
        .dir("sys/class/block/loop0")
        .dir("sys/class/block/zram0/device");

    let gpu = "sys/devices/pci0000:00/0000:00:08.1/0000:03:00.0";
    f.pci(gpu, "0x030000", "0x1002", "0x7590")
        .write(&format!("{gpu}/mem_info_vram_total"), "17179869184")
        .link(&format!("{gpu}/driver"), "sys/bus/pci/drivers/amdgpu")
        .link("sys/class/drm/card0/device", gpu);

    f.dir("sys/class/net/lo")
        .dir("sys/class/net/docker0")
        .write("sys/class/net/enp5s0/address", "00:00:5e:00:53:01")
        .write("sys/class/net/enp5s0/speed", "2500")
        .write("sys/class/net/wlan0/address", "00:00:5e:00:53:02")
        .write("sys/class/net/wlan0/speed", "-1")
        .dir("sys/class/net/wlan0/wireless");
    let nic = "sys/devices/pci0000:00/0000:00:02.0/0000:05:00.0";
    f.pci(nic, "0x020000", "0x8086", "0x1521")
        .link(&format!("{nic}/driver"), "sys/bus/pci/drivers/igb")
        .link("sys/class/net/enp5s0/device", nic)
        .dir("sys/class/net/wlan0/device");

    f.write("proc/sys/kernel/osrelease", "6.1.0-example\n")
        .write("proc/1/comm", "systemd\n")
        .write(
            "etc/os-release",
            "NAME=Example\nPRETTY_NAME=\"Example Linux \\\"Nine\\\"\"\nVERSION_ID=9\n",
        )
        .write("usr/lib64/libgallium-25.1.7.so", "");
    f
}

fn denied_root(f: &Fixture, paths: &[&str]) -> crate::SysRoot {
    paths.iter().fold(f.root(), |root, path| root.deny(path))
}

#[test]
fn amd_desktop_is_fully_described() {
    let fixture = amd_desktop();
    let root = denied_root(
        &fixture,
        &[
            "sys/class/dmi/id/product_serial",
            "sys/class/dmi/id/board_serial",
            "sys/firmware/dmi/tables/DMI",
        ],
    );
    let session = Session {
        session_type: Some("wayland".into()),
        x11_display: Some(":0".into()),
        desktop: Some("KDE".into()),
        ..Default::default()
    };
    let (inv, failures) = collect_from(&root, session);
    assert!(failures.is_empty(), "{failures:?}");

    let cpu = &inv.cpus[0];
    assert_eq!(value(&cpu.model_name), "Example AMD 2-Core");
    assert_eq!(value(&cpu.physical_cores), 2);
    assert_eq!(value(&cpu.logical_cores), 4);
    assert_eq!(value(&cpu.base_mhz), 3800.0);
    assert_eq!(value(&cpu.max_mhz), 5200.0);
    assert_eq!(value(&cpu.governor), "powersave");
    assert_eq!(value(&cpu.energy_perf_preference), "performance");
    assert_eq!(value(&cpu.flags), ["fpu", "sse2", "avx2"]);
    assert!(cpu.performance_cores.is_absent());
    let caches: Vec<_> = cpu
        .caches
        .iter()
        .map(|c| (c.level, c.kind, c.size_kib, c.instances))
        .collect();
    assert_eq!(
        caches,
        [
            (1, CacheKind::Data, 32, 2),
            (1, CacheKind::Instruction, 32, 2),
            (2, CacheKind::Unified, 1024, 2),
            (3, CacheKind::Unified, 32768, 1),
        ]
    );

    let memory = inv.memory.unwrap();
    assert_eq!(value(&memory.total_bytes), 32_768_000 * 1024);
    assert!(memory.modules_restriction.is_some());

    let board = inv.board.unwrap();
    assert_eq!(value(&board.board_name), "EX-B650");
    assert!(
        board.product_name.is_absent(),
        "placeholder must be dropped"
    );
    assert!(board.system_serial.is_restricted());
    assert!(board.board_serial.is_restricted());
    assert!(
        board.chassis_serial.is_absent(),
        "no file, nothing to unlock"
    );

    assert_eq!(inv.storage.len(), 1);
    let disk = &inv.storage[0];
    assert_eq!(disk.kind, StorageKind::Nvme);
    assert_eq!(value(&disk.model), "Example NVMe SSD");
    assert_eq!(value(&disk.capacity_bytes), 2_000_409_264 * 512);
    assert!(!value(&disk.rotational));
    assert_eq!(value(&disk.link), "PCIe 4.0 x4 (max PCIe 5.0 x4)");
    assert_eq!(value(&disk.controller), "Samsung device 0xa80a");

    assert_eq!(inv.gpus.len(), 1);
    let gpu = &inv.gpus[0];
    assert_eq!(value(&gpu.model), "Navi 44 [Example]");
    assert_eq!(value(&gpu.driver), "amdgpu");
    assert_eq!(value(&gpu.pci_slot), "0000:03:00.0");
    assert_eq!(value(&gpu.vram_bytes), 17_179_869_184);

    let names: Vec<_> = inv.network.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["enp5s0", "wlan0"]);
    assert_eq!(
        value(&inv.network[0].model),
        "Intel Corporation Example Gigabit"
    );
    assert_eq!(value(&inv.network[0].driver), "igb");
    assert_eq!(value(&inv.network[0].link_speed_mbps), 2500);
    assert!(value(&inv.network[1].is_wireless));
    assert!(inv.network[1].link_speed_mbps.is_absent());

    let os = inv.os.unwrap();
    assert_eq!(value(&os.distro_name), "Example Linux \"Nine\"");
    assert_eq!(value(&os.distro_version), "9");
    assert_eq!(value(&os.kernel_release), "6.1.0-example");
    assert_eq!(value(&os.init_system), "systemd");
    assert_eq!(value(&os.display_server), DisplayServer::Wayland);
    assert_eq!(value(&os.desktop), "KDE");
    assert_eq!(value(&os.graphics_driver), "amdgpu");
    assert_eq!(value(&os.mesa_version), "25.1.7");
}

#[test]
fn intel_laptop_with_sata_and_proprietary_driver() {
    let f = Fixture::new();
    f.cpuinfo(2, "GenuineIntel", "Example Intel")
        .cpu(0, 0, 0)
        .cpu(1, 0, 0)
        .write(
            "sys/devices/system/cpu/cpu0/cpufreq/base_frequency",
            "2400000",
        );

    let ahci = "sys/devices/pci0000:00/0000:00:1f.2";
    f.pci(ahci, "0x010601", "0x8086", "0x8d02")
        .write("usr/share/misc/pci.ids", PCI_IDS);
    let disk = format!("{ahci}/ata3/host2/target2:0:0/2:0:0:0/block/sda");
    f.write(&format!("{disk}/size"), "1000215216")
        .write(&format!("{disk}/queue/rotational"), "1")
        .write(&format!("{disk}/device/model"), "Example HDD")
        .link("sys/class/block/sda", &disk)
        .write("sys/class/ata_link/link3/sata_spd", "6.0 Gbps");

    let gpu = "sys/devices/pci0000:00/0000:00:01.0/0000:01:00.0";
    f.pci(gpu, "0x030200", "0x10de", "0x0001")
        .link(&format!("{gpu}/driver"), "sys/bus/pci/drivers/nvidia")
        .write("sys/module/nvidia/version", "999.1");

    let (inv, _) = f.collect();
    assert_eq!(value(&inv.cpus[0].base_mhz), 2400.0);
    assert_eq!(value(&inv.cpus[0].physical_cores), 1);
    let disk = &inv.storage[0];
    assert_eq!(disk.kind, StorageKind::Sata);
    assert!(value(&disk.rotational));
    assert_eq!(value(&disk.link), "SATA 6.0 Gbps");
    assert_eq!(
        value(&disk.controller),
        "Intel Corporation Example SATA AHCI"
    );
    assert_eq!(value(&inv.gpus[0].vendor), "NVIDIA");
    assert_eq!(value(&inv.gpus[0].model), "device 0x0001");
    assert_eq!(value(&inv.os.unwrap().graphics_driver), "nvidia 999.1");
}

#[test]
fn multi_socket_counts_each_package_apart() {
    let f = Fixture::new();
    f.cpuinfo(8, "GenuineIntel", "Example Xeon");
    // Core ids repeat across sockets.
    for (id, package, core) in [
        (0, 0, 0),
        (1, 0, 1),
        (2, 1, 0),
        (3, 1, 1),
        (4, 0, 0),
        (5, 0, 1),
        (6, 1, 0),
        (7, 1, 1),
    ] {
        f.cpu(id, package, core);
        f.cache(
            id,
            0,
            (
                3,
                "Unified",
                "25600K",
                if package == 0 { "0-1,4-5" } else { "2-3,6-7" },
            ),
        );
    }
    let (inv, _) = f.collect();
    assert_eq!(inv.cpus.len(), 2);
    for cpu in &inv.cpus {
        assert_eq!(value(&cpu.physical_cores), 2);
        assert_eq!(value(&cpu.logical_cores), 4);
        assert_eq!(cpu.caches[0].instances, 1);
    }
}

#[test]
fn hybrid_cpu_reports_both_core_types() {
    let f = Fixture::new();
    f.cpuinfo(4, "GenuineIntel", "Example Hybrid")
        .cpu(0, 0, 0)
        .cpu(1, 0, 0)
        .cpu(2, 0, 8)
        .cpu(3, 0, 9)
        .write("sys/devices/cpu_core/cpus", "0-1")
        .write("sys/devices/cpu_atom/cpus", "2-3")
        .cache(0, 0, (1, "Data", "48K", "0-1"))
        .cache(2, 0, (1, "Data", "32K", "2"))
        .cache(3, 0, (1, "Data", "32K", "3"));
    let (inv, _) = f.collect();
    let cpu = &inv.cpus[0];
    assert_eq!(value(&cpu.physical_cores), 3);
    assert_eq!(value(&cpu.performance_cores), 1);
    assert_eq!(value(&cpu.efficiency_cores), 2);
    assert_eq!(cpu.caches.len(), 2, "different sizes are listed apart");
}

#[test]
fn virtual_machine_without_dmi() {
    let f = Fixture::new();
    f.cpuinfo(1, "GenuineIntel", "Virtual CPU");
    f.write("proc/meminfo", "MemTotal: 2048 kB\nSwapTotal: 0 kB\n");
    let disk = "sys/devices/pci0000:00/0000:00:04.0/virtio1/block/vda";
    f.write(&format!("{disk}/size"), "41943040")
        .dir(&format!("{disk}/device"))
        .link("sys/class/block/vda", disk);
    let (inv, _) = f.collect();
    assert!(inv.board.is_none());
    assert!(inv.memory.unwrap().modules_restriction.is_none());
    assert_eq!(inv.storage[0].kind, StorageKind::Virtual);
    // No sysfs topology: the CPU still comes from /proc/cpuinfo.
    assert_eq!(value(&inv.cpus[0].logical_cores), 1);
    assert!(inv.cpus[0].physical_cores.is_absent());
    assert_eq!(value(&inv.os.unwrap().display_server), DisplayServer::None);
}

#[test]
fn empty_system_reports_failures_without_panicking() {
    let f = Fixture::new();
    let (inv, failures) = f.collect();
    assert!(inv.cpus.is_empty() && inv.storage.is_empty() && inv.gpus.is_empty());
    assert!(inv.board.is_none());
    let failed: Vec<_> = failures.iter().map(|f| f.provider.as_str()).collect();
    assert_eq!(failed, ["cpu", "memory", "storage", "network", "os"]);
}

#[test]
fn denied_sources_are_restricted_and_others_still_load() {
    let fixture = amd_desktop();
    let root = denied_root(
        &fixture,
        &[
            "proc/meminfo",
            "sys/class/dmi/id/bios_version",
            "sys/class/block",
        ],
    );
    let (inv, failures) = collect_from(&root, Session::default());
    assert!(inv.memory.unwrap().total_bytes.is_restricted());
    let board = inv.board.unwrap();
    assert!(board.bios_version.is_restricted());
    assert!(board.bios_vendor.is_present());
    assert!(inv.storage.is_empty());
    assert_eq!(inv.gpus.len(), 1);
    let messages: Vec<_> = failures.iter().map(|f| f.error.to_string()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages.iter().all(|m| m.starts_with("permission denied")));
}

#[test]
fn malformed_content_is_ignored() {
    let fixture = amd_desktop();
    let cpu0 = "sys/devices/system/cpu/cpu0";
    fixture
        .write("proc/meminfo", "MemTotal: lots\n\u{1}garbage")
        .write("proc/cpuinfo", "not a cpuinfo file")
        .write(&format!("{cpu0}/topology/core_id"), "x")
        .write(
            &format!("{cpu0}/cache/index0/size"),
            "99999999999999999999K",
        )
        .write(&format!("{cpu0}/cpufreq/cpuinfo_max_freq"), "-5")
        .write("sys/devices/cpu_core/cpus", "0-4294967295")
        .write("sys/class/block/nvme0n1/size", "18446744073709551615")
        .write("sys/class/net/enp5s0/speed", "4294967295")
        .write("etc/os-release", "PRETTY_NAME=\"\nVERSION_ID\n=");
    let (inv, failures) = fixture.collect();
    assert!(inv.cpus[0].model_name.is_absent());
    assert!(inv.cpus[0].physical_cores.is_absent());
    assert!(inv.cpus[0].performance_cores.is_absent());
    assert!(inv.memory.unwrap().total_bytes.is_absent());
    assert!(inv.storage[0].capacity_bytes.is_absent());
    assert!(inv.network[0].link_speed_mbps.is_absent());
    let failed: Vec<_> = failures.iter().map(|f| f.provider.as_str()).collect();
    assert_eq!(failed, ["cpu", "memory"]);
}

#[test]
fn amd_gpu_reports_the_slot_link_not_the_internal_one() {
    let f = Fixture::new();
    let port = "sys/devices/pci0000:00/0000:00:02.0";
    let upstream = format!("{port}/0000:03:00.0");
    let downstream = format!("{upstream}/0000:04:00.0");
    let gpu = format!("{downstream}/0000:05:00.0");
    f.pci(port, "0x060400", "0x8086", "0x0001")
        .pci(&upstream, "0x060400", "0x1002", "0x1478")
        .pci(&downstream, "0x060400", "0x1002", "0x1479")
        .pci(&gpu, "0x030000", "0x1002", "0x7590");
    for (dir, speed) in [(&upstream, "8.0 GT/s PCIe"), (&gpu, "32.0 GT/s PCIe")] {
        f.write(&format!("{dir}/current_link_speed"), speed)
            .write(&format!("{dir}/current_link_width"), "16");
    }
    let (inv, _) = f.collect();
    assert_eq!(inv.gpus.len(), 1);
    assert_eq!(value(&inv.gpus[0].link), "PCIe 3.0 x16");
}

#[test]
fn emmc_hardware_areas_are_not_disks() {
    let f = Fixture::new();
    for name in ["mmcblk0", "mmcblk0boot0", "mmcblk0boot1", "mmcblk0rpmb"] {
        f.write(&format!("sys/class/block/{name}/size"), "8192")
            .dir(&format!("sys/class/block/{name}/device"));
    }
    let (inventory, _) = f.collect();
    let names: Vec<_> = inventory.storage.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["mmcblk0"]);
}

#[test]
fn firmware_framebuffer_is_not_a_gpu_but_soc_gpus_are() {
    let f = Fixture::new();
    for (card, device, driver) in [
        ("card0", "simple-framebuffer.0", "simple-framebuffer"),
        ("card1", "gpu.1", "vc4-drm"),
    ] {
        let dir = format!("sys/devices/platform/{device}");
        f.link(
            &format!("{dir}/driver"),
            &format!("sys/bus/platform/drivers/{driver}"),
        )
        .link(&format!("sys/class/drm/{card}/device"), &dir);
    }
    let (inventory, _) = f.collect();
    assert_eq!(inventory.gpus.len(), 1);
    assert_eq!(value(&inventory.gpus[0].driver), "vc4-drm");
    let os = inventory.os.expect("os section");
    assert_eq!(value(&os.graphics_driver), "vc4-drm");
}

fn failed(failures: &[crate::ProviderFailure]) -> Vec<&str> {
    failures.iter().map(|f| f.provider.as_str()).collect()
}

#[test]
fn unreadable_listings_are_partial_failures() {
    for (path, provider) in [
        ("sys/bus/pci/devices", "gpu"),
        ("sys/class/drm", "gpu"),
        ("sys/devices/system/cpu", "cpu"),
        ("sys/devices/system/cpu/cpu0/cache", "cpu"),
        ("usr/lib64", "os"),
        ("etc/os-release", "os"),
    ] {
        let f = amd_desktop();
        if path == "etc/os-release" {
            f.write(path, "NAME=Example\n");
        }
        let (inventory, failures) = collect_from(&denied_root(&f, &[path]), Session::default());
        assert_eq!(failed(&failures), [provider], "{path}");
        assert!(failures[0].error.to_string().contains(path), "{path}");
        assert_eq!(inventory.cpus.len(), 1, "{path}");
        assert_eq!(inventory.storage.len(), 1, "{path}");
    }
}

#[test]
fn a_failed_pci_listing_keeps_the_platform_gpus() {
    let f = Fixture::new();
    f.write("sys/bus/pci/devices", "not a directory")
        .link("sys/class/drm/card0/device", "sys/devices/platform/gpu.0");
    let (inventory, failures) = f.collect();
    assert_eq!(inventory.gpus.len(), 1);
    assert!(failed(&failures).contains(&"gpu"));
}

#[test]
fn short_dmi_placeholders_are_absent_only_as_whole_values() {
    let f = Fixture::new();
    let dmi = "sys/class/dmi/id";
    f.write(&format!("{dmi}/sys_vendor"), "N/A")
        .write(&format!("{dmi}/product_name"), "0")
        .write(&format!("{dmi}/board_vendor"), "O.E.M.")
        .write(&format!("{dmi}/board_name"), "N/A-100")
        .write(&format!("{dmi}/bios_version"), "0.10");
    let board = f.collect().0.board.expect("board section");
    assert!(board.system_vendor.is_absent());
    assert!(board.product_name.is_absent());
    assert!(board.board_vendor.is_absent());
    assert_eq!(value(&board.board_name), "N/A-100");
    assert_eq!(value(&board.bios_version), "0.10");
}

#[test]
fn os_release_backslashes_are_literal_inside_single_quotes() {
    let f = Fixture::new();
    f.write(
        "etc/os-release",
        "PRETTY_NAME='Example \\o/ Linux'\nVERSION_ID=\"1\\\"2\"\n",
    );
    let os = f.collect().0.os.expect("os section");
    assert_eq!(value(&os.distro_name), "Example \\o/ Linux");
    assert_eq!(value(&os.distro_version), "1\"2");
}

#[test]
fn a_denied_path_is_not_reported_as_missing() {
    let f = Fixture::new();
    let root = denied_root(&f, &["sys/class/dmi/id"]);
    assert!(root.exists("sys/class/dmi/id"));
    assert!(!root.exists("sys/class/dmi/other"));
}

#[test]
fn every_firmware_framebuffer_driver_is_ignored() {
    let f = Fixture::new();
    let drivers = ["efi-framebuffer", "vesa-framebuffer", "of-display"];
    for (i, driver) in drivers.iter().enumerate() {
        let dir = format!("sys/devices/platform/{driver}.0");
        f.link(
            &format!("{dir}/driver"),
            &format!("sys/bus/platform/drivers/{driver}"),
        )
        .link(&format!("sys/class/drm/card{i}/device"), &dir);
    }
    assert!(f.collect().0.gpus.is_empty());
}

#[test]
fn a_denied_wireless_probe_does_not_mean_wireless() {
    let f = Fixture::new();
    f.dir("sys/class/net/eth0/device");
    let root = denied_root(&f, &["sys/class/net/eth0/wireless"]);
    let (inventory, _) = collect_from(&root, Session::default());
    assert!(inventory.network[0].is_wireless.is_absent());
}

#[test]
fn a_disk_that_cannot_be_inspected_is_a_partial_failure() {
    let f = Fixture::new();
    for name in ["sda", "sdb"] {
        f.write(&format!("sys/class/block/{name}/size"), "8192")
            .dir(&format!("sys/class/block/{name}/device"));
    }
    let root = denied_root(&f, &["sys/class/block/sda/partition"]);
    let (inventory, failures) = collect_from(&root, Session::default());
    let names: Vec<_> = inventory.storage.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["sdb"]);
    assert!(failures.iter().any(|f| f.provider == "storage"));
}

#[test]
fn permission_errors_do_not_promise_the_helper() {
    let error = crate::InventoryError::PermissionDenied {
        path: "/proc/meminfo".into(),
    };
    assert_eq!(error.to_string(), "permission denied reading /proc/meminfo");
}
