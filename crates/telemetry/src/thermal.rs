//! `/sys/class/thermal` zones that no hwmon chip already covers.

use crate::device::{Identities, Sighting, strip_numbered};
use crate::reading::{Device, Kind, Reading};
use crate::root::{SysRoot, origin};
use model::{MetricId, SourceKind};
use std::collections::{HashMap, HashSet};

const CLASS: &str = "sys/class/thermal";

/// Zone types and chip names differ in `-`/`_` and an index suffix.
fn normalized(name: &str) -> String {
    let name = name.replace('-', "_");
    match name.rsplit_once('_') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base.into(),
        _ => name,
    }
}

/// The device behind a zone, if any, and its kinds of trip points. Trip
/// temperatures are left out: firmware may change them.
fn mark(root: &SysRoot, dir: &str) -> Option<String> {
    // Without the numbers given in probe order, like any device path.
    let device = root.resolve(&format!("{dir}/device"));
    let mut mark = device.map_or_else(String::new, |path| strip_numbered(&path));
    for file in root.list(dir) {
        if file.starts_with("trip_point_") && file.ends_with("_type") {
            let trip = root.optional(&format!("{dir}/{file}"))?;
            mark += &format!("\n{file}={trip}");
        }
    }
    Some(mark)
}

/// `hwmon` holds the readings collected from hwmon.
pub(crate) fn collect(
    root: &SysRoot,
    hwmon: &[Reading],
    ids: &mut Identities,
    repeated: &mut HashSet<String>,
    out: &mut Vec<Reading>,
) {
    let chips: Vec<String> = hwmon
        .iter()
        .filter_map(|r| r.origin.chip.as_deref().map(normalized))
        .collect();
    let has = |chip: &str| chips.iter().any(|c| c == chip);
    let mut dirs = Vec::new();
    let mut found = Vec::new();
    for zone in root.list(CLASS) {
        if !zone.starts_with("thermal_zone") {
            continue;
        }
        let dir = format!("{CLASS}/{zone}");
        let Some(inode) = root.inode(&dir) else {
            continue;
        };
        found.push(Sighting {
            path: String::new(),
            inode,
            name: root.name(&format!("{dir}/type")),
            mark: {
                let dir = dir.clone();
                move || mark(root, &dir)
            },
        });
        dirs.push(dir);
    }
    let mut zones = Vec::new();
    for (dir, id) in dirs.into_iter().zip(ids.update(found)) {
        // A zone whose type was never readable has nothing to be shown as.
        let Some(kind) = id.name else {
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
        zones.push((dir, kind, id.key));
    }
    // A type that was ever shared names its zone, so that the rows of two
    // histories never look the same.
    let mut count: HashMap<&str, u32> = HashMap::new();
    for (_, kind, _) in &zones {
        *count.entry(kind).or_default() += 1;
    }
    for (kind, n) in count {
        if n > 1 {
            repeated.insert(kind.to_owned());
        }
    }
    for (dir, kind, key) in zones {
        let path = format!("{dir}/temp");
        let Some(state) = root.measure(&path, Kind::Temperature, 1e3) else {
            continue;
        };
        let label = if repeated.contains(&kind) {
            let zone = dir.rsplit('/').next().unwrap_or_default();
            format!("{kind} ({zone})")
        } else {
            kind.clone()
        };
        out.push(Reading {
            id: MetricId::new(format!("thermal/{key}")),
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
