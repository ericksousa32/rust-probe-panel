//! `/sys/class/thermal` zones that no hwmon chip already covers.

use crate::reading::{Device, Kind, Reading};
use crate::root::{SysRoot, origin};
use model::{MetricId, SourceKind};
use std::collections::HashMap;

const CLASS: &str = "sys/class/thermal";

/// Zone types and chip names differ in `-`/`_` and an index suffix.
fn normalized(name: &str) -> String {
    let name = name.replace('-', "_");
    match name.rsplit_once('_') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base.into(),
        _ => name,
    }
}

/// `hwmon` holds the readings collected from hwmon.
pub(crate) fn collect(root: &SysRoot, hwmon: &[Reading], out: &mut Vec<Reading>) {
    let chips: Vec<String> = hwmon
        .iter()
        .filter_map(|r| r.origin.chip.as_deref().map(normalized))
        .collect();
    let has = |chip: &str| chips.iter().any(|c| c == chip);
    let mut seen: HashMap<String, u32> = HashMap::new();
    for zone in root.list(CLASS) {
        if !zone.starts_with("thermal_zone") {
            continue;
        }
        let dir = format!("{CLASS}/{zone}");
        let Some(kind) = root.name(&format!("{dir}/type")) else {
            continue;
        };
        let covered = has(&normalized(&kind))
            || (kind == "x86_pkg_temp" && has("coretemp"))
            || root.list(&dir).iter().any(|f| f.starts_with("hwmon"))
            // Firmware placeholder that always reads 20 °C.
            || kind == "INT3400 Thermal";
        if covered {
            continue;
        }
        let count = seen.entry(kind.clone()).or_default();
        *count += 1;
        let path = format!("{dir}/temp");
        let Some(state) = root.measure(&path, Kind::Temperature, 1e3) else {
            continue;
        };
        let label = if *count > 1 {
            format!("{kind} #{count}")
        } else {
            kind.clone()
        };
        out.push(Reading {
            id: MetricId::new(format!("thermal/{kind}/{count}")),
            device: Device {
                key: "thermal".into(),
                title: "Thermal zones".into(),
            },
            label,
            kind: Kind::Temperature,
            state,
            origin: origin(SourceKind::Sysfs, &path, None, Some(&kind)),
        });
    }
}
