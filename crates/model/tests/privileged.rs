//! Helper protocol: strict parsing, validation and merge. All data is made up.

use model::inventory::{BoardInfo, Inventory, MemoryInfo};
use model::privileged::{
    Applied, HelperReport, MAX_MODULES, ModuleReading, PROTOCOL_VERSION, Reading, Rejected,
    has_restricted,
};
use model::{DataSource, Field, SourceKind, field};

fn report() -> HelperReport {
    HelperReport {
        protocol_version: PROTOCOL_VERSION,
        system_serial: Reading::Value("NEW-SYSTEM".into()),
        board_serial: Reading::Missing,
        chassis_serial: Reading::Failed,
        memory_modules: Reading::Value(vec![ModuleReading {
            slot: Some("SLOT 0".into()),
            size_bytes: Some(1 << 30),
            ..Default::default()
        }]),
    }
}

fn source() -> DataSource {
    DataSource::new(SourceKind::Sysfs, "/sys/example")
}

fn restricted_inventory() -> Inventory {
    Inventory {
        board: Some(BoardInfo {
            system_serial: Field::restricted(source()),
            board_serial: Field::restricted(source()),
            chassis_serial: Field::restricted(source()),
            ..Default::default()
        }),
        memory: Some(MemoryInfo {
            modules_restriction: Some(source()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn round_trips_and_rejects_unknown_fields_and_variants() {
    let json = serde_json::to_string(&report()).unwrap();
    assert_eq!(
        serde_json::from_str::<HelperReport>(&json).unwrap(),
        report()
    );
    for (from, to) in [
        ("{\"protocol_version\"", "{\"extra\":1,\"protocol_version\""),
        ("\"slot\"", "\"extra\":1,\"slot\""),
        ("\"missing\"", "\"surprise\""),
    ] {
        let bad = json.replacen(from, to, 1);
        assert_ne!(bad, json);
        assert!(serde_json::from_str::<HelperReport>(&bad).is_err(), "{to}");
    }
}

#[test]
fn validation_rejects_versions_text_counts_and_ranges() {
    assert_eq!(report().validate(), Ok(()));
    let mut r = report();
    r.protocol_version += 1;
    assert_eq!(r.validate(), Err(Rejected::Version));
    let long = "x".repeat(129);
    let bad = [
        "",
        "  ",
        "a\nb",
        "a\u{1b}[0m",
        "a\u{202e}b",
        "\u{2066}a",
        "a\u{200b}b",
        "\u{feff}a",
        &long,
    ];
    for text in bad {
        let mut r = report();
        r.board_serial = Reading::Value(text.into());
        assert_eq!(r.validate(), Err(Rejected::Text));
    }
    let mut r = report();
    r.memory_modules = Reading::Value(vec![ModuleReading::default(); MAX_MODULES + 1]);
    assert_eq!(r.validate(), Err(Rejected::TooManyModules));
    for bad in [
        ModuleReading {
            size_bytes: Some(0),
            ..Default::default()
        },
        ModuleReading {
            size_bytes: Some(u64::MAX),
            ..Default::default()
        },
        ModuleReading {
            speed_mts: Some(u32::MAX),
            ..Default::default()
        },
    ] {
        let mut r = report();
        r.memory_modules = Reading::Value(vec![bad]);
        assert_eq!(r.validate(), Err(Rejected::Range));
    }
}

#[test]
fn apply_fills_restricted_fields_only() {
    let mut inventory = restricted_inventory();
    assert!(has_restricted(&inventory));
    report().apply(&mut inventory);
    let board = inventory.board.as_ref().unwrap();
    assert_eq!(board.system_serial, field("NEW-SYSTEM".into(), source()));
    assert!(board.board_serial.is_absent());
    assert!(board.chassis_serial.is_restricted());
    let memory = inventory.memory.as_ref().unwrap();
    assert_eq!(memory.modules.len(), 1);
    assert_eq!(
        memory.modules[0].slot.sourced().unwrap().source.kind,
        SourceKind::Dmi
    );
    assert!(memory.modules_restriction.is_none());
}

#[test]
fn apply_never_overwrites_present_or_absent_fields() {
    let mut inventory = Inventory {
        board: Some(BoardInfo {
            system_serial: field("OLD".into(), source()),
            board_serial: Field::Absent,
            ..Default::default()
        }),
        memory: Some(MemoryInfo::default()),
        ..Default::default()
    };
    let before = inventory.clone();
    let mut all = report();
    all.board_serial = Reading::Value("NEW-BOARD".into());
    all.chassis_serial = Reading::Value("NEW-CHASSIS".into());
    all.apply(&mut inventory);
    assert_eq!(inventory, before);
    assert!(!has_restricted(&inventory));
}

#[test]
fn apply_reports_how_much_was_resolved() {
    let mut inventory = restricted_inventory();
    let mut all_failed = report();
    all_failed.system_serial = Reading::Failed;
    all_failed.board_serial = Reading::Failed;
    all_failed.memory_modules = Reading::Failed;
    assert_eq!(all_failed.apply(&mut inventory), Applied::Nothing);
    assert_eq!(report().apply(&mut inventory), Applied::Partial);
    let mut rest = report();
    rest.chassis_serial = Reading::Missing;
    assert_eq!(rest.apply(&mut inventory), Applied::Complete);
}

/// `bank` was added before the protocol was released, so it is still version 1;
/// a report without it must keep loading, as must an inventory saved before.
#[test]
fn modules_without_a_bank_still_load() {
    let json = serde_json::to_string(&report()).unwrap();
    let old = json.replacen("\"bank\":null,", "", 1);
    assert_ne!(old, json);
    assert_eq!(
        serde_json::from_str::<HelperReport>(&old).unwrap(),
        report()
    );
    let module: model::inventory::MemoryModule = serde_json::from_str("{}").unwrap();
    assert!(module.bank.is_absent());
}
