//! Block devices, their controller and negotiated link.

use crate::pci::{self, PciIds};
use crate::sysroot::{SysRoot, source};
use crate::{InventoryError, InventoryProvider, InventorySection, io_error};
use model::inventory::{StorageDevice, StorageKind};
use model::{Field, Inventory, field};

const BLOCK: &str = "sys/class/block";

/// Virtual and stacked devices that are not drives.
const SKIPPED: [&str; 8] = ["loop", "ram", "zram", "dm-", "md", "sr", "fd", "nbd"];

/// Reads `/sys/class/block`. Serial numbers are deliberately not collected.
pub struct StorageProvider {
    root: SysRoot,
}

impl StorageProvider {
    pub fn new(root: SysRoot) -> Self {
        Self { root }
    }

    fn device(
        &self,
        name: &str,
        db: &PciIds,
        failure: &mut Option<InventoryError>,
    ) -> Option<StorageDevice> {
        let dir = format!("{BLOCK}/{name}");
        // eMMC boot and replay-protected areas are part of the chip, not disks.
        let emmc_area =
            name.starts_with("mmcblk") && (name.contains("boot") || name.ends_with("rpmb"));
        if emmc_area || SKIPPED.iter().any(|p| name.starts_with(p)) {
            return None;
        }
        // A disk that cannot be inspected is left out and reported.
        let mut probe = |file: &str| {
            let path = format!("{dir}/{file}");
            self.root
                .probe(&path)
                .map_err(|e| {
                    failure.get_or_insert_with(|| io_error(&path, e));
                })
                .ok()
        };
        let skipped = probe("partition")?
            // Per-path nodes of NVMe multipath.
            || self.root.text(&format!("{dir}/hidden")).as_deref() == Some("1")
            || !probe("device")?;
        if skipped {
            return None;
        }

        let capacity_bytes = self.root.field(&format!("{dir}/size"), |t| {
            t.parse::<u64>().ok()?.checked_mul(512)
        });
        let removable = self.root.text(&format!("{dir}/removable")).as_deref() == Some("1");
        // Card readers with no card inserted.
        if removable && capacity_bytes.value() == Some(&0) {
            return None;
        }

        let path = self.root.resolve(&dir).unwrap_or_default();
        let kind = if name.starts_with("nvme") {
            StorageKind::Nvme
        } else if path.contains("/usb") {
            StorageKind::Usb
        } else if path.contains("/virtio") || path.contains("/vbd-") {
            StorageKind::Virtual
        } else if path.contains("/ata") {
            StorageKind::Sata
        } else {
            StorageKind::Other
        };

        let controller_dir = pci::ancestor(&self.root, &path)
            .map(str::to_owned)
            .or_else(|| {
                // With multipath the block device hangs off a virtual subsystem.
                let controller = name.get(..name.rfind('n')?)?;
                let path = self
                    .root
                    .resolve(&format!("sys/class/nvme/{controller}/device"))?;
                pci::ancestor(&self.root, &path).map(str::to_owned)
            });

        let link = match (kind, &controller_dir) {
            (StorageKind::Nvme, Some(dir)) => pci::link(&self.root, dir),
            (StorageKind::Sata, _) => self.sata_link(&path),
            _ => Field::Absent,
        };

        let mut model = self.root.string(&format!("{dir}/device/model"));
        if model.is_absent() {
            model = self.root.string(&format!("{dir}/device/name"));
        }

        Some(StorageDevice {
            name: name.to_owned(),
            kind,
            model,
            capacity_bytes,
            rotational: self
                .root
                .field(&format!("{dir}/queue/rotational"), |t| match t {
                    "0" => Some(false),
                    "1" => Some(true),
                    _ => None,
                }),
            link,
            controller: controller_dir
                .map_or(Field::Absent, |dir| pci::full_name(&self.root, db, &dir)),
        })
    }

    /// Speed of the `ataN` port found in the device path.
    fn sata_link(&self, path: &str) -> Field<String> {
        let Some(port) = path
            .split('/')
            .find_map(|c| c.strip_prefix("ata")?.parse::<u32>().ok())
        else {
            return Field::Absent;
        };
        let file = format!("sys/class/ata_link/link{port}/sata_spd");
        match self.root.text(&file) {
            Some(speed) if speed.ends_with("Gbps") => field(format!("SATA {speed}"), source(&file)),
            _ => Field::Absent,
        }
    }
}

impl InventoryProvider for StorageProvider {
    fn name(&self) -> &str {
        "storage"
    }

    fn sections(&self) -> &[InventorySection] {
        &[InventorySection::Storage]
    }

    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
        let names = self.root.list(BLOCK).map_err(|e| io_error(BLOCK, e))?;
        let db = PciIds::load(&self.root);
        let mut failure = None;
        inventory.storage.extend(
            names
                .iter()
                .filter_map(|name| self.device(name, &db, &mut failure)),
        );
        failure.map_or(Ok(()), Err)
    }
}
