//! Memory totals; physical modules need the SMBIOS table.

use crate::sysroot::{SysRoot, source};
use crate::{InventoryError, InventoryProvider, InventorySection, io_error, parse_error};
use model::inventory::MemoryInfo;
use model::{Field, Inventory, field};
use std::io::ErrorKind;

const MEMINFO: &str = "proc/meminfo";
/// Raw SMBIOS table, readable only by root.
const DMI_TABLE: &str = "sys/firmware/dmi/tables/DMI";

/// Reads `/proc/meminfo` and probes access to the SMBIOS table.
pub struct MemoryProvider {
    root: SysRoot,
}

impl MemoryProvider {
    pub fn new(root: SysRoot) -> Self {
        Self { root }
    }
}

/// Value of a `Key:   123 kB` line, in bytes.
fn meminfo_bytes(text: &str, key: &str) -> Field<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
        .and_then(|kib| kib.checked_mul(1024))
        .map_or(Field::Absent, |bytes| field(bytes, source(MEMINFO)))
}

impl InventoryProvider for MemoryProvider {
    fn name(&self) -> &str {
        "memory"
    }

    fn sections(&self) -> &[InventorySection] {
        &[InventorySection::Memory]
    }

    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
        let mut memory = MemoryInfo::default();
        match self.root.open(DMI_TABLE) {
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                memory.modules_restriction = Some(source(DMI_TABLE));
            }
            // No SMBIOS, or readable but not parsed by this provider.
            _ => {}
        }

        let result = match self.root.read(MEMINFO) {
            Ok(text) => {
                memory.total_bytes = meminfo_bytes(&text, "MemTotal");
                memory.swap_total_bytes = meminfo_bytes(&text, "SwapTotal");
                if memory.total_bytes.is_present() {
                    Ok(())
                } else {
                    Err(parse_error(MEMINFO, "no MemTotal value"))
                }
            }
            Err(e) => {
                if e.kind() == ErrorKind::PermissionDenied {
                    memory.total_bytes = Field::restricted(source(MEMINFO));
                }
                Err(io_error(MEMINFO, e))
            }
        };
        inventory.memory = Some(memory);
        result
    }
}
