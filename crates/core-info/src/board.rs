//! Motherboard and firmware identification from the kernel's DMI attributes.

use crate::sysroot::{SysRoot, non_empty};
use crate::{InventoryError, InventoryProvider, InventorySection};
use model::inventory::BoardInfo;
use model::{Field, Inventory};

const DMI: &str = "sys/class/dmi/id";

/// Filler strings vendors leave in the firmware tables.
const PLACEHOLDERS: [&str; 11] = [
    "to be filled by o.e.m.",
    "default string",
    "system manufacturer",
    "system product name",
    "system serial number",
    "not specified",
    "not applicable",
    "none",
    "n/a",
    "0",
    "o.e.m.",
];

/// Trimmed firmware text; `None` when empty or a vendor placeholder.
pub fn dmi_text(text: &str) -> Option<String> {
    non_empty(text).filter(|t| !PLACEHOLDERS.contains(&t.to_ascii_lowercase().as_str()))
}

/// Reads `/sys/class/dmi/id`. Serial numbers there are root-only.
pub struct BoardProvider {
    root: SysRoot,
}

impl BoardProvider {
    pub fn new(root: SysRoot) -> Self {
        Self { root }
    }

    fn attribute(&self, name: &str) -> Field<String> {
        self.root.field(&format!("{DMI}/{name}"), dmi_text)
    }
}

impl InventoryProvider for BoardProvider {
    fn name(&self) -> &str {
        "board"
    }

    fn sections(&self) -> &[InventorySection] {
        &[InventorySection::Board]
    }

    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
        // Many VMs and ARM boards have no DMI at all; that is not a failure.
        if !self.root.exists(DMI) {
            return Ok(());
        }
        inventory.board = Some(BoardInfo {
            system_vendor: self.attribute("sys_vendor"),
            product_name: self.attribute("product_name"),
            board_vendor: self.attribute("board_vendor"),
            board_name: self.attribute("board_name"),
            bios_vendor: self.attribute("bios_vendor"),
            bios_version: self.attribute("bios_version"),
            bios_date: self.attribute("bios_date"),
            system_serial: self.attribute("product_serial"),
            board_serial: self.attribute("board_serial"),
            chassis_serial: self.attribute("chassis_serial"),
        });
        Ok(())
    }
}
