//! Physical network interfaces.

use crate::pci::{self, PciIds};
use crate::sysroot::{SysRoot, parent, source};
use crate::{InventoryError, InventoryProvider, InventorySection, io_error};
use model::inventory::NetworkInterface;
use model::{Field, Inventory, field};

const NET: &str = "sys/class/net";

/// Reads `/sys/class/net`, skipping virtual interfaces.
pub struct NetworkProvider {
    root: SysRoot,
}

impl NetworkProvider {
    pub fn new(root: SysRoot) -> Self {
        Self { root }
    }

    /// PCI name, or the product string of a USB adapter.
    fn model(&self, device: &str, db: &PciIds) -> Field<String> {
        let Some(path) = self.root.resolve(device) else {
            return Field::Absent;
        };
        if path.contains("/usb") {
            // The interface points at a USB function; its parent is the device.
            return parent(&path).map_or(Field::Absent, |usb| {
                self.root.string(&format!("{usb}/product"))
            });
        }
        pci::ancestor(&self.root, &path)
            .map_or(Field::Absent, |dir| pci::full_name(&self.root, db, dir))
    }
}

impl InventoryProvider for NetworkProvider {
    fn name(&self) -> &str {
        "network"
    }

    fn sections(&self) -> &[InventorySection] {
        &[InventorySection::Network]
    }

    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
        let names = self.root.list(NET).map_err(|e| io_error(NET, e))?;
        let db = PciIds::load(&self.root);
        for name in names {
            let dir = format!("{NET}/{name}");
            let device = format!("{dir}/device");
            // Loopback, bridges, veth and tunnels have no backing device.
            if !self.root.exists(&device) {
                continue;
            }
            // Only a confirmed directory makes an interface wireless, and only
            // two confirmed absences make it wired.
            let probes = ["wireless", "phy80211"].map(|n| self.root.probe(&format!("{dir}/{n}")));
            let wireless = if probes.iter().any(|p| matches!(p, Ok(true))) {
                field(true, source(&dir))
            } else if probes.iter().all(|p| p.is_ok()) {
                field(false, source(&dir))
            } else {
                Field::Absent
            };
            inventory.network.push(NetworkInterface {
                mac: self.root.field(&format!("{dir}/address"), |t| {
                    t.chars()
                        .any(|c| c != '0' && c != ':')
                        .then(|| t.to_owned())
                }),
                driver: self
                    .root
                    .link_name(&format!("{device}/driver"))
                    .map_or(Field::Absent, |d| {
                        field(d, source(&format!("{device}/driver")))
                    }),
                // Reads fail or return -1 while the link is down.
                link_speed_mbps: self.root.field(&format!("{dir}/speed"), |t| {
                    t.parse::<u32>().ok().filter(|&s| s > 0 && s != u32::MAX)
                }),
                is_wireless: wireless,
                model: self.model(&device, &db),
                name,
            });
        }
        Ok(())
    }
}
