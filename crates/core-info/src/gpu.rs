//! Graphics adapters, found on the PCI bus even when no driver is bound.

use crate::pci::{self, PciIds};
use crate::sysroot::{SysRoot, parent, source};
use crate::{InventoryError, InventoryProvider, InventorySection};
use model::inventory::GpuInfo;
use model::{Field, Inventory, field};

const PCI: &str = "sys/bus/pci/devices";
const DRM: &str = "sys/class/drm";
/// Drivers that only reuse the screen set up by the firmware; not a GPU.
const FIRMWARE_FRAMEBUFFERS: [&str; 5] = [
    "simple-framebuffer",
    "simpledrm",
    "efi-framebuffer",
    "vesa-framebuffer",
    "of-display",
];

/// Reads PCI display-class devices and non-PCI DRM cards.
pub struct GpuProvider {
    root: SysRoot,
}

impl GpuProvider {
    pub fn new(root: SysRoot) -> Self {
        Self { root }
    }
}

/// AMD cards put their own PCIe switch in front of the GPU, and the GPU's own
/// link is internal to the card. The slot link is the one of the outermost AMD
/// bridge.
fn slot_device(root: &SysRoot, dir: &str) -> String {
    const AMD: &str = "0x1002";
    let is_amd = |d: &str| root.text(&format!("{d}/vendor")).as_deref() == Some(AMD);
    let Some(mut path) = root.resolve(dir) else {
        return dir.to_owned();
    };
    while is_amd(&path) {
        match parent(&path) {
            Some(up) if is_amd(up) => path = up.to_owned(),
            _ => break,
        }
    }
    path
}

/// Device directories of every graphics adapter. A listing that fails goes to
/// `failure`, and the adapters found elsewhere are still returned.
pub(crate) fn adapters(root: &SysRoot, failure: &mut Option<InventoryError>) -> Vec<String> {
    let mut dirs: Vec<String> = root
        .list_or_note(PCI, failure)
        .iter()
        .map(|address| format!("{PCI}/{address}"))
        // PCI base class 0x03: display controller.
        .filter(|dir| {
            root.text(&format!("{dir}/class"))
                .is_some_and(|c| c.starts_with("0x03"))
        })
        .collect();
    // SoC GPUs sit on the platform bus instead.
    for card in root.list_or_note(DRM, failure) {
        let is_card = card
            .strip_prefix("card")
            .is_some_and(|n| n.parse::<u32>().is_ok());
        let dir = format!("{DRM}/{card}/device");
        let framebuffer = root
            .link_name(&format!("{dir}/driver"))
            .is_some_and(|d| FIRMWARE_FRAMEBUFFERS.contains(&d.as_str()));
        if is_card
            && !framebuffer
            && root
                .resolve(&dir)
                .is_some_and(|path| pci::ancestor(root, &path).is_none())
        {
            dirs.push(dir);
        }
    }
    dirs
}

impl InventoryProvider for GpuProvider {
    fn name(&self) -> &str {
        "gpu"
    }

    fn sections(&self) -> &[InventorySection] {
        &[InventorySection::Gpu]
    }

    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
        let db = PciIds::load(&self.root);
        let mut failure = None;
        for dir in adapters(&self.root, &mut failure) {
            let address = dir.rsplit('/').next().filter(|n| pci::is_address(n));
            // amdgpu publishes a marketing name; otherwise use pci.ids.
            let mut model = self.root.string(&format!("{dir}/product_name"));
            if model.is_absent() {
                model = pci::device_name(&self.root, &db, &dir);
            }
            inventory.gpus.push(GpuInfo {
                vendor: pci::vendor_name(&self.root, &db, &dir),
                model,
                driver: self
                    .root
                    .link_name(&format!("{dir}/driver"))
                    .map_or(Field::Absent, |d| {
                        field(d, source(&format!("{dir}/driver")))
                    }),
                pci_slot: address.map_or(Field::Absent, |a| field(a.to_owned(), source(&dir))),
                vram_bytes: self
                    .root
                    .field(&format!("{dir}/mem_info_vram_total"), |t| t.parse().ok()),
                link: pci::link(&self.root, &slot_device(&self.root, &dir)),
            });
        }
        failure.map_or(Ok(()), Err)
    }
}
