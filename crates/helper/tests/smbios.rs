//! Synthetic SMBIOS tables; no data from a real machine.

use helper::smbios::{Malformed, memory_modules};
use model::privileged::{
    HelperReport, MAX_MODULES, MAX_OUTPUT_BYTES, MAX_TEXT_CHARS, ModuleReading, PROTOCOL_VERSION,
    Reading,
};
use std::fs;

/// Structure with a formatted area of `length` bytes and the given strings.
fn structure(kind: u8, length: u8, fields: &[(usize, &[u8])], strings: &[&str]) -> Vec<u8> {
    let mut bytes = vec![0; usize::from(length)];
    bytes[0] = kind;
    bytes[1] = length;
    for &(at, value) in fields {
        bytes[at..at + value.len()].copy_from_slice(value);
    }
    for s in strings {
        bytes.extend_from_slice(s.as_bytes());
        bytes.push(0);
    }
    bytes.push(0);
    if strings.is_empty() {
        bytes.push(0);
    }
    bytes
}

fn device(size: u16) -> Vec<u8> {
    structure(
        17,
        0x5c,
        &[
            (0x0c, &size.to_le_bytes()),
            (0x10, &[1]),
            (0x11, &[4]),
            (0x12, &[0x1a]),
            (0x15, &3200u16.to_le_bytes()),
            (0x17, &[2]),
            (0x1a, &[3]),
            (0x20, &2933u16.to_le_bytes()),
        ],
        &["SLOT A", "Example Memory", "EX-1234  ", "BANK 0"],
    )
}

#[test]
fn reads_a_module_and_skips_other_structures_and_empty_slots() {
    let mut table = structure(0, 0x18, &[], &["Example BIOS"]);
    table.extend(device(8192));
    table.extend(device(0));
    table.extend(structure(127, 4, &[], &[]));
    table.extend([0xde, 0xad]); // ignored after the end marker
    let modules = memory_modules(&table).unwrap();
    assert_eq!(modules.len(), 1);
    let m = &modules[0];
    assert_eq!(m.slot.as_deref(), Some("SLOT A"));
    assert_eq!(m.bank.as_deref(), Some("BANK 0"));
    assert_eq!(m.size_bytes, Some(8 << 30));
    assert_eq!(m.kind.as_deref(), Some("DDR4"));
    assert_eq!(m.speed_mts, Some(3200));
    assert_eq!(m.configured_speed_mts, Some(2933));
    assert_eq!(m.manufacturer.as_deref(), Some("Example Memory"));
    assert_eq!(m.part_number.as_deref(), Some("EX-1234"));
}

#[test]
fn size_units_and_extended_values() {
    let size = |table: Vec<u8>| memory_modules(&table).unwrap()[0].size_bytes;
    assert_eq!(size(device(0x8000 | 512)), Some(512 << 10));
    assert_eq!(size(device(0xffff)), None);
    let extended = structure(
        17,
        0x5c,
        &[
            (0x0c, &0x7fffu16.to_le_bytes()),
            (0x15, &[0xff, 0xff]),
            (0x1c, &65536u32.to_le_bytes()),
            (0x54, &70_000u32.to_le_bytes()),
        ],
        &[],
    );
    let m = &memory_modules(&extended).unwrap()[0];
    assert_eq!(m.size_bytes, Some(64 << 30));
    assert_eq!(m.speed_mts, Some(70_000));
}

#[test]
fn short_structures_and_bad_string_indexes_give_no_value() {
    let old = structure(17, 0x15, &[(0x0c, &[0, 4]), (0x10, &[9])], &["only"]);
    let m = &memory_modules(&old).unwrap()[0];
    assert_eq!(m.slot, None);
    assert_eq!(m.speed_mts, None);
    assert_eq!(m.manufacturer, None);
}

#[test]
fn truncated_and_inconsistent_tables_are_rejected() {
    let whole = device(1024);
    for length in [1, 3, 0x20, 0x5c, whole.len() - 1] {
        assert_eq!(memory_modules(&whole[..length]), Err(Malformed), "{length}");
    }
    for length in [0, 3] {
        assert_eq!(memory_modules(&[17, length, 0, 0, 0, 0]), Err(Malformed));
    }
    // Too short to hold the size field.
    assert_eq!(memory_modules(&structure(17, 8, &[], &[])), Err(Malformed));
    assert_eq!(memory_modules(&[]), Ok(Vec::new()));
}

#[test]
fn too_many_modules_are_rejected() {
    let table: Vec<u8> = (0..=MAX_MODULES).flat_map(|_| device(1024)).collect();
    assert_eq!(memory_modules(&table), Err(Malformed));
}

#[test]
fn collect_reads_only_fixed_paths_and_flags_what_fails() {
    let root = std::env::temp_dir().join(format!("probe-helper-{}", std::process::id()));
    let dmi = root.join("sys/class/dmi/id");
    fs::create_dir_all(&dmi).unwrap();
    fs::write(dmi.join("product_serial"), "FIXTURE-1\n").unwrap();
    fs::write(dmi.join("board_serial"), "To Be Filled By O.E.M.\n").unwrap();
    // A directory cannot be read as a file.
    fs::create_dir_all(dmi.join("chassis_serial")).unwrap();
    let tables = root.join("sys/firmware/dmi/tables");
    fs::create_dir_all(&tables).unwrap();
    // A giant table is refused instead of being cut.
    fs::write(tables.join("DMI"), vec![0; 1024 * 1024 + 1]).unwrap();
    let report = helper::collect(&root);
    assert_eq!(report.protocol_version, PROTOCOL_VERSION);
    assert_eq!(report.system_serial, Reading::Value("FIXTURE-1".into()));
    assert_eq!(report.board_serial, Reading::Missing);
    assert_eq!(report.chassis_serial, Reading::Failed);
    assert_eq!(report.memory_modules, Reading::Failed);
    assert_eq!(report.validate(), Ok(()));

    fs::write(tables.join("DMI"), device(2048)).unwrap();
    assert!(matches!(helper::collect(&root).memory_modules, Reading::Value(m) if m.len() == 1));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_oversized_module_list_does_not_lose_the_serials() {
    let text = Some("\u{1d11e}".repeat(MAX_TEXT_CHARS));
    let module = ModuleReading {
        slot: text.clone(),
        manufacturer: text.clone(),
        part_number: text,
        ..Default::default()
    };
    let report = HelperReport {
        protocol_version: PROTOCOL_VERSION,
        system_serial: Reading::Value("FIXTURE".into()),
        board_serial: Reading::Missing,
        chassis_serial: Reading::Missing,
        memory_modules: Reading::Value(vec![module; MAX_MODULES]),
    };
    assert!(serde_json::to_vec(&report).unwrap().len() > MAX_OUTPUT_BYTES);
    let json = helper::encode(report).expect("encoded");
    assert!(json.len() <= MAX_OUTPUT_BYTES);
    let sent: HelperReport = serde_json::from_slice(&json).unwrap();
    assert_eq!(sent.system_serial, Reading::Value("FIXTURE".into()));
    assert_eq!(sent.memory_modules, Reading::Failed);
}
