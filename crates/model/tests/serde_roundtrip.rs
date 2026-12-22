//! Serde round-trip of the main model types.

use model::inventory::{
    BoardInfo, CacheKind, CpuCache, CpuInfo, DisplayServer, GpuInfo, MemoryInfo, MemoryModule,
    NetworkInterface, OsInfo, StorageDevice, StorageKind,
};
use model::{
    DataSource, Field, Inventory, MetricId, ParamValue, Report, SCHEMA_VERSION, Sample,
    SensorOrigin, Severity, SourceKind, Statistics, TestEvent, TestKind, TestResult, TestStatus,
    Unit, UnixMillis, field,
};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::fmt::Debug;

fn roundtrip<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T) {
    let json = serde_json::to_string(value).expect("serialize");
    let back: T = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(&back, value, "json: {json}");
}

fn sysfs(path: &str) -> DataSource {
    DataSource::new(SourceKind::Sysfs, path)
}

fn full_inventory() -> Inventory {
    Inventory {
        cpus: vec![CpuInfo {
            vendor: field("AuthenticAMD".into(), sysfs("/proc/cpuinfo")),
            model_name: field("CPU X".into(), DataSource::kind_only(SourceKind::Procfs)),
            physical_cores: field(8, sysfs("/sys/devices/system/cpu")),
            logical_cores: field(16, sysfs("/sys/devices/system/cpu")),
            performance_cores: Field::Absent,
            efficiency_cores: Field::Absent,
            base_mhz: field(3800.5, sysfs("base_frequency")),
            max_mhz: Field::Absent,
            caches: vec![CpuCache {
                level: 3,
                kind: CacheKind::Unified,
                size_kib: 32768,
                instances: 1,
            }],
            flags: field(
                vec!["avx2".into()],
                DataSource::kind_only(SourceKind::Procfs),
            ),
            governor: Field::Absent,
            energy_perf_preference: Field::Absent,
        }],
        memory: Some(MemoryInfo {
            total_bytes: field(1 << 35, DataSource::kind_only(SourceKind::Procfs)),
            swap_total_bytes: Field::Absent,
            modules_restriction: None,
            modules: vec![MemoryModule {
                slot: field("A2".into(), DataSource::kind_only(SourceKind::Dmi)),
                speed_mts: field(6000, DataSource::kind_only(SourceKind::Dmi)),
                ..Default::default()
            }],
        }),
        board: Some(BoardInfo {
            bios_version: field("1.0".into(), sysfs("/sys/class/dmi/id/bios_version")),
            ..Default::default()
        }),
        storage: vec![StorageDevice {
            name: "nvme0n1".into(),
            kind: StorageKind::Nvme,
            model: Field::Absent,
            capacity_bytes: field(1_000_000_000_000, sysfs("size")),
            rotational: field(false, sysfs("queue/rotational")),
            link: Field::Absent,
            controller: Field::Absent,
        }],
        gpus: vec![GpuInfo::default()],
        network: vec![NetworkInterface {
            name: "eth0".into(),
            mac: Field::Absent,
            driver: Field::Absent,
            link_speed_mbps: field(1000, sysfs("speed")),
            is_wireless: Field::Absent,
            model: field("NIC".into(), sysfs("device")),
        }],
        os: Some(OsInfo {
            display_server: field(
                DisplayServer::Wayland,
                DataSource::kind_only(SourceKind::Command),
            ),
            ..Default::default()
        }),
    }
}

fn sample() -> Sample {
    Sample {
        metric: MetricId::new("cpu.package.temp"),
        value: 61.25,
        unit: Unit::Celsius,
        timestamp: UnixMillis(1_700_000_000_123),
        origin: SensorOrigin {
            source: DataSource::new(SourceKind::Hwmon, "/sys/class/hwmon/hwmon2/temp1_input"),
            chip: Some("k10temp".into()),
            label: Some("Tctl".into()),
        },
    }
}

fn test_result(status: TestStatus) -> TestResult {
    let mut parameters = BTreeMap::new();
    parameters.insert("threads".into(), ParamValue::Int(16));
    parameters.insert("ratio".into(), ParamValue::Float(0.75));
    parameters.insert("verify".into(), ParamValue::Bool(true));
    parameters.insert("pattern".into(), ParamValue::Text("walking-ones".into()));
    TestResult {
        id: "stress.memory.pattern".into(),
        name: "RAM: bit patterns".into(),
        kind: TestKind::Stress,
        parameters,
        started_at: UnixMillis(1),
        finished_at: Some(UnixMillis(60_001)),
        status,
        statistics: vec![Statistics {
            metric: MetricId::new("mem.bandwidth"),
            unit: Unit::Other("GB/s".into()),
            count: 10,
            mean: 50.5,
            min: 49.0,
            max: 52.0,
            std_dev: 0.8,
            p50: Some(50.4),
            p95: Some(51.8),
            p99: None,
        }],
        events: vec![TestEvent {
            timestamp: UnixMillis(30_000),
            severity: Severity::Critical,
            code: "thermal_limit".into(),
            message: "95 °C reached".into(),
        }],
    }
}

#[test]
fn inventory_roundtrip() {
    roundtrip(&full_inventory());
    roundtrip(&Inventory::default());
}

#[test]
fn sample_roundtrip() {
    roundtrip(&sample());
}

#[test]
fn test_result_roundtrip_all_statuses() {
    for status in [
        TestStatus::Pending,
        TestStatus::Running,
        TestStatus::Passed,
        TestStatus::Failed {
            reason: "bit flip".into(),
        },
        TestStatus::Cancelled,
        TestStatus::Aborted {
            reason: "watchdog".into(),
        },
    ] {
        roundtrip(&test_result(status));
    }
}

#[test]
fn report_roundtrip() {
    let mut report = Report::new("0.1.0");
    report.inventory = Some(full_inventory());
    report.samples.push(sample());
    report.tests.push(test_result(TestStatus::Passed));
    assert_eq!(report.schema_version, SCHEMA_VERSION);
    roundtrip(&report);
}

#[test]
fn missing_optional_fields_default() {
    let json = r#"{"schema_version":1,"generated_at":0,"tool_version":"x"}"#;
    let report: Report = serde_json::from_str(json).expect("minimal report");
    assert!(report.inventory.is_none() && report.samples.is_empty() && report.tests.is_empty());

    let inv: Inventory = serde_json::from_str(r#"{"cpus":[{}]}"#).expect("empty cpu");
    assert!(inv.cpus[0].model_name.is_absent());
}

#[test]
fn wire_format_is_stable() {
    let json = serde_json::to_value(sample()).unwrap();
    assert_eq!(json["unit"], "celsius");
    assert_eq!(json["timestamp"], 1_700_000_000_123u64);
    assert_eq!(json["origin"]["source"]["kind"], "hwmon");

    let status = serde_json::to_value(TestStatus::Aborted { reason: "x".into() }).unwrap();
    assert_eq!(status["state"], "aborted");

    let params = serde_json::to_value(&test_result(TestStatus::Passed).parameters).unwrap();
    assert_eq!(params["threads"], 16);
    assert_eq!(params["verify"], true);
}

#[test]
fn field_states_have_distinct_wire_forms() {
    let denied: Field<u32> = Field::restricted(sysfs("/sys/x"));
    let json = serde_json::to_value(&denied).unwrap();
    assert_eq!(json["restricted"]["locator"], "/sys/x");
    roundtrip(&denied);
    roundtrip(&Field::<u32>::Absent);
    assert_eq!(
        serde_json::to_string(&Field::<u32>::Absent).unwrap(),
        "null"
    );
}

#[test]
fn version_1_fields_still_load() {
    let json = r#"{"cpus":[{"logical_cores":{"value":4,"source":{"kind":"sysfs"}},
        "governor":null}],"memory":{"modules":[]}}"#;
    let inv: Inventory = serde_json::from_str(json).expect("version 1 inventory");
    assert_eq!(inv.cpus[0].logical_cores.value(), Some(&4));
    assert!(inv.cpus[0].governor.is_absent());
    assert!(inv.memory.unwrap().modules_restriction.is_none());
}
