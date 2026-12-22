//! Protocol between the panel and the privileged helper.
//!
//! The helper runs as root and prints one [`HelperReport`] as JSON. The panel
//! treats it as untrusted: unknown fields are rejected, every value is checked
//! by [`HelperReport::validate`], and [`HelperReport::apply`] only fills
//! fields that were restricted.

use crate::inventory::{Inventory, MemoryModule};
use crate::source::{DataSource, Field, SourceKind, field};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// Upper bound for the helper's output.
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;
pub const MAX_MODULES: usize = 256;
pub const MAX_TEXT_CHARS: usize = 128;
const MAX_MODULE_BYTES: u64 = 16 << 40;
const MAX_SPEED_MTS: u32 = 1_000_000;

/// Outcome of reading one restricted source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reading<T> {
    Value(T),
    /// The system does not provide it.
    Missing,
    /// It could not be read; asking again may work.
    Failed,
}

/// One populated memory slot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleReading {
    pub slot: Option<String>,
    pub bank: Option<String>,
    pub size_bytes: Option<u64>,
    pub kind: Option<String>,
    pub speed_mts: Option<u32>,
    pub configured_speed_mts: Option<u32>,
    pub manufacturer: Option<String>,
    pub part_number: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperReport {
    pub protocol_version: u32,
    pub system_serial: Reading<String>,
    pub board_serial: Reading<String>,
    pub chassis_serial: Reading<String>,
    pub memory_modules: Reading<Vec<ModuleReading>>,
}

/// How much of what was restricted a report resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Complete,
    Partial,
    Nothing,
}

/// Why a report was rejected. Never carries the offending value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejected {
    Version,
    Text,
    TooManyModules,
    Range,
}

/// Invisible characters: zero width ones and those that reorder the text
/// around them.
pub fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{061c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
    )
}

fn check_text(text: &str) -> Result<(), Rejected> {
    let ok = !text.trim().is_empty()
        && text.chars().count() <= MAX_TEXT_CHARS
        && !text.chars().any(|c| c.is_control() || is_invisible(c));
    ok.then_some(()).ok_or(Rejected::Text)
}

impl HelperReport {
    pub fn validate(&self) -> Result<(), Rejected> {
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(Rejected::Version);
        }
        for serial in [
            &self.system_serial,
            &self.board_serial,
            &self.chassis_serial,
        ] {
            if let Reading::Value(text) = serial {
                check_text(text)?;
            }
        }
        let Reading::Value(modules) = &self.memory_modules else {
            return Ok(());
        };
        if modules.len() > MAX_MODULES {
            return Err(Rejected::TooManyModules);
        }
        for m in modules {
            for text in [&m.slot, &m.bank, &m.kind, &m.manufacturer, &m.part_number]
                .into_iter()
                .flatten()
            {
                check_text(text)?;
            }
            let size_ok = m.size_bytes.is_none_or(|s| s > 0 && s <= MAX_MODULE_BYTES);
            let speeds_ok = [m.speed_mts, m.configured_speed_mts]
                .into_iter()
                .flatten()
                .all(|s| s > 0 && s <= MAX_SPEED_MTS);
            if !size_ok || !speeds_ok {
                return Err(Rejected::Range);
            }
        }
        Ok(())
    }

    /// Fills the restricted fields of `inventory`; present and absent ones are
    /// left alone. Call [`HelperReport::validate`] first.
    pub fn apply(&self, inventory: &mut Inventory) -> Applied {
        let before = restricted_count(inventory);
        self.fill_restricted(inventory);
        match restricted_count(inventory) {
            0 => Applied::Complete,
            after if after < before => Applied::Partial,
            _ => Applied::Nothing,
        }
    }

    fn fill_restricted(&self, inventory: &mut Inventory) {
        if let Some(board) = &mut inventory.board {
            fill(&mut board.system_serial, &self.system_serial);
            fill(&mut board.board_serial, &self.board_serial);
            fill(&mut board.chassis_serial, &self.chassis_serial);
        }
        let Some(memory) = &mut inventory.memory else {
            return;
        };
        let Some(restriction) = &memory.modules_restriction else {
            return;
        };
        let source = DataSource {
            kind: SourceKind::Dmi,
            locator: restriction.locator.clone(),
        };
        match &self.memory_modules {
            Reading::Value(modules) => {
                if memory.modules.is_empty() {
                    memory.modules = modules.iter().map(|m| module(m, &source)).collect();
                }
                memory.modules_restriction = None;
            }
            Reading::Missing => memory.modules_restriction = None,
            Reading::Failed => {}
        }
    }
}

/// `true` while something the helper can read is still restricted.
pub fn has_restricted(inventory: &Inventory) -> bool {
    restricted_count(inventory) > 0
}

/// Restricted items the helper is able to read.
fn restricted_count(inventory: &Inventory) -> usize {
    let serials = inventory.board.as_ref().map_or(0, |b| {
        [&b.system_serial, &b.board_serial, &b.chassis_serial]
            .iter()
            .filter(|f| f.is_restricted())
            .count()
    });
    let modules = inventory
        .memory
        .as_ref()
        .is_some_and(|m| m.modules_restriction.is_some());
    serials + usize::from(modules)
}

fn fill(target: &mut Field<String>, reading: &Reading<String>) {
    let Field::Restricted { restricted } = target else {
        return;
    };
    match reading {
        Reading::Value(value) => *target = field(value.clone(), restricted.clone()),
        Reading::Missing => *target = Field::Absent,
        Reading::Failed => {}
    }
}

fn module(reading: &ModuleReading, source: &DataSource) -> MemoryModule {
    fn optional<T: Clone>(value: &Option<T>, source: &DataSource) -> Field<T> {
        value
            .clone()
            .map_or(Field::Absent, |v| field(v, source.clone()))
    }
    MemoryModule {
        slot: optional(&reading.slot, source),
        bank: optional(&reading.bank, source),
        size_bytes: optional(&reading.size_bytes, source),
        kind: optional(&reading.kind, source),
        speed_mts: optional(&reading.speed_mts, source),
        configured_speed_mts: optional(&reading.configured_speed_mts, source),
        manufacturer: optional(&reading.manufacturer, source),
        part_number: optional(&reading.part_number, source),
    }
}
