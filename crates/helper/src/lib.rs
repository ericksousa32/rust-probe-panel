//! What the privileged helper reads. Paths are fixed; the root is a parameter
//! only so tests can use fixtures, and the binary always passes `/`.

pub mod smbios;

use model::privileged::{
    HelperReport, MAX_OUTPUT_BYTES, MAX_TEXT_CHARS, ModuleReading, PROTOCOL_VERSION, Reading,
    is_invisible,
};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const DMI_ID: &str = "sys/class/dmi/id";
const DMI_TABLE: &str = "sys/firmware/dmi/tables/DMI";
/// Far above real SMBIOS tables, which take a few KiB.
const MAX_TABLE_BYTES: usize = 1024 * 1024;
const MAX_ATTRIBUTE_BYTES: usize = 4096;

/// Reads the three serial numbers and the SMBIOS table under `root`.
pub fn collect(root: &Path) -> HelperReport {
    let serial = |name: &str| serial(&root.join(DMI_ID).join(name));
    HelperReport {
        protocol_version: PROTOCOL_VERSION,
        system_serial: serial("product_serial"),
        board_serial: serial("board_serial"),
        chassis_serial: serial("chassis_serial"),
        memory_modules: modules(&root.join(DMI_TABLE)),
    }
}

/// The report as JSON within [`MAX_OUTPUT_BYTES`]. A module list too large for
/// it is marked as failed, so the serial numbers still arrive.
pub fn encode(mut report: HelperReport) -> Option<Vec<u8>> {
    let fits = |report: &HelperReport| {
        serde_json::to_vec(report)
            .ok()
            .filter(|json| json.len() <= MAX_OUTPUT_BYTES)
    };
    fits(&report).or_else(|| {
        report.memory_modules = Reading::Failed;
        fits(&report)
    })
}

/// At most `limit` bytes; a longer file is an error, not a truncated value.
fn read_bounded(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

/// Printable, bounded firmware text without vendor filler.
fn clean(bytes: &[u8]) -> Option<String> {
    let text: String = String::from_utf8_lossy(bytes)
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible(c))
        .collect();
    let text: String = text.trim().chars().take(MAX_TEXT_CHARS).collect();
    core_info::dmi_text(&text).filter(|t| !t.eq_ignore_ascii_case("unknown"))
}

fn serial(path: &Path) -> Reading<String> {
    match read_bounded(path, MAX_ATTRIBUTE_BYTES) {
        Ok(bytes) => clean(&bytes).map_or(Reading::Missing, Reading::Value),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Reading::Missing,
        Err(_) => Reading::Failed,
    }
}

fn modules(path: &Path) -> Reading<Vec<ModuleReading>> {
    match read_bounded(path, MAX_TABLE_BYTES) {
        Ok(table) => smbios::memory_modules(&table).map_or(Reading::Failed, Reading::Value),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Reading::Missing,
        Err(_) => Reading::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn firmware_text_loses_zero_width_characters() {
        let text = "\u{feff}EX\u{200b}-\u{200d}12\u{2060}34";
        assert_eq!(clean(text.as_bytes()).as_deref(), Some("EX-1234"));
        assert_eq!(clean("\u{200b}\u{feff}".as_bytes()), None);
    }

    #[test]
    fn firmware_text_loses_control_and_bidi_characters() {
        let text = "\u{202e}EX\u{200f}-\u{2067}12\u{061c}34\u{2069}\n";
        assert_eq!(clean(text.as_bytes()).as_deref(), Some("EX-1234"));
    }
}
