//! Memory devices (type 17) of an SMBIOS structure table. The table comes from
//! firmware, so every access is bounds-checked.

use crate::clean;
use model::privileged::{MAX_MODULES, ModuleReading};

const MEMORY_DEVICE: u8 = 17;
const END_OF_TABLE: u8 = 127;
const HEADER: usize = 4;

/// The table is truncated or inconsistent.
#[derive(Debug, PartialEq, Eq)]
pub struct Malformed;

struct Structure<'a> {
    kind: u8,
    /// Header included, so offsets match the specification.
    formatted: &'a [u8],
    strings: &'a [u8],
}

impl Structure<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.formatted.get(at).copied()
    }

    fn word(&self, at: usize) -> Option<u16> {
        let bytes = self.formatted.get(at..at + 2)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    }

    fn dword(&self, at: usize) -> Option<u32> {
        let bytes = self.formatted.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    /// String referenced by the index at `at`; indexes start at 1.
    fn string(&self, at: usize) -> Option<String> {
        let index = usize::from(self.byte(at)?).checked_sub(1)?;
        clean(self.strings.split(|&b| b == 0).nth(index)?)
    }
}

/// Splits off the first structure and returns it with the rest of the table.
fn next(table: &[u8]) -> Result<(Structure<'_>, &[u8]), Malformed> {
    let length = usize::from(*table.get(1).ok_or(Malformed)?);
    if length < HEADER || length > table.len() {
        return Err(Malformed);
    }
    let (formatted, after) = table.split_at(length);
    // The string set ends with two NULs, even when it is empty.
    let end = after
        .windows(2)
        .position(|w| w == [0, 0])
        .ok_or(Malformed)?;
    let structure = Structure {
        kind: formatted[0],
        formatted,
        strings: &after[..end],
    };
    Ok((structure, &after[end + 2..]))
}

fn memory_type(code: u8) -> Option<&'static str> {
    Some(match code {
        0x0f => "SDRAM",
        0x12 => "DDR",
        0x13 => "DDR2",
        0x14 => "DDR2 FB-DIMM",
        0x18 => "DDR3",
        0x1a => "DDR4",
        0x1b => "LPDDR",
        0x1c => "LPDDR2",
        0x1d => "LPDDR3",
        0x1e => "LPDDR4",
        0x20 => "HBM",
        0x21 => "HBM2",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        0x24 => "HBM3",
        _ => return None,
    })
}

/// Size field: bit 15 selects KiB over MiB; `0x7FFF` defers to the extended
/// size in MiB and `0xFFFF` means unknown.
fn size_bytes(device: &Structure<'_>, size: u16) -> Option<u64> {
    match size {
        0 | 0xffff => None,
        0x7fff => {
            let mib = device.dword(0x1c)? & 0x7fff_ffff;
            Some(u64::from(mib) << 20)
        }
        n if n & 0x8000 != 0 => Some(u64::from(n & 0x7fff) << 10),
        n => Some(u64::from(n) << 20),
    }
    .filter(|&bytes| bytes > 0 && bytes <= 16 << 40)
}

/// Speed in MT/s; `0xFFFF` defers to the 32-bit field at `extended`.
fn speed(device: &Structure<'_>, at: usize, extended: usize) -> Option<u32> {
    let speed = match device.word(at)? {
        0xffff => device.dword(extended)? & 0x7fff_ffff,
        n => u32::from(n),
    };
    (speed > 0 && speed <= 1_000_000).then_some(speed)
}

/// Populated memory slots; empty ones are skipped.
pub fn memory_modules(mut table: &[u8]) -> Result<Vec<ModuleReading>, Malformed> {
    let mut modules = Vec::new();
    while !table.is_empty() {
        let (device, rest) = next(table)?;
        table = rest;
        match device.kind {
            END_OF_TABLE => break,
            MEMORY_DEVICE => {}
            _ => continue,
        }
        let size = device.word(0x0c).ok_or(Malformed)?;
        if size == 0 {
            continue;
        }
        if modules.len() == MAX_MODULES {
            return Err(Malformed);
        }
        modules.push(ModuleReading {
            slot: device.string(0x10),
            bank: device.string(0x11),
            size_bytes: size_bytes(&device, size),
            kind: device.byte(0x12).and_then(memory_type).map(str::to_owned),
            speed_mts: speed(&device, 0x15, 0x54),
            configured_speed_mts: speed(&device, 0x20, 0x58),
            manufacturer: device.string(0x17),
            part_number: device.string(0x1a),
        });
    }
    Ok(modules)
}
