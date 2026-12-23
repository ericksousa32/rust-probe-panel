//! `/sys/class/hwmon`: temperatures, fans, voltages, currents, power and
//! frequencies.

use crate::device::{device, is_suspended, stable_path};
use crate::reading::{Kind, Reading, State};
use crate::root::{SysRoot, number, origin};
use model::{MetricId, SourceKind};
use std::collections::{BTreeMap, HashMap};

const CLASS: &str = "sys/class/hwmon";
const GPU_DRIVERS: [&str; 4] = ["amdgpu", "i915", "xe", "nouveau"];

/// Attribute prefix, kind, raw units per displayed unit, fallback label.
const CHANNELS: [(&str, Kind, f64, &str); 6] = [
    ("temp", Kind::Temperature, 1e3, "Temperature"),
    ("fan", Kind::Fan, 1.0, "Fan"),
    ("in", Kind::Voltage, 1e3, "Voltage"),
    ("curr", Kind::Current, 1e3, "Current"),
    ("power", Kind::Power, 1e6, "Power"),
    ("freq", Kind::Frequency, 1e6, "Frequency"),
];

pub(crate) fn collect(root: &SysRoot, out: &mut Vec<Reading>) {
    let mut seen: HashMap<String, u32> = HashMap::new();
    for entry in root.list(CLASS) {
        let dir = format!("{CLASS}/{entry}");
        let chip = root
            .name(&format!("{dir}/name"))
            .unwrap_or_else(|| "unknown".into());
        let path = stable_path(root, &dir);
        // Two chips on one device with one name: told apart by their order.
        let mut key = format!("{chip}@{path}");
        let count = seen.entry(key.clone()).or_default();
        *count += 1;
        if *count > 1 {
            key = format!("{key}#{count}");
        }
        chip_readings(root, &dir, &chip, &path, &key, out);
    }
}

/// Channel table index and number of `temp2_input`, `power1_average`...
fn channel(file: &str) -> Option<(usize, u64, &str)> {
    let (name, attribute) = file.split_once('_')?;
    let digits = name.find(|c: char| c.is_ascii_digit())?;
    let (prefix, index) = name.split_at(digits);
    let table = CHANNELS.iter().position(|c| c.0 == prefix)?;
    let used = attribute == "input" || (prefix == "power" && attribute == "average");
    used.then_some((table, index.parse().ok()?, attribute))
}

fn chip_readings(
    root: &SysRoot,
    dir: &str,
    chip: &str,
    path: &str,
    key: &str,
    out: &mut Vec<Reading>,
) {
    // Indices may have gaps; `_input` wins over `_average`.
    let mut files = BTreeMap::new();
    for file in root.list(dir) {
        if let Some((table, index, attribute)) = channel(&file)
            && (attribute == "input" || !files.contains_key(&(table, index)))
        {
            files.insert((table, index), file.clone());
        }
    }
    let asleep = GPU_DRIVERS.contains(&chip) && is_suspended(root, dir);
    for ((table, index), file) in files {
        let (prefix, kind, scale, fallback) = CHANNELS[table];
        let source = format!("{dir}/{file}");
        let label = root.name(&format!("{dir}/{prefix}{index}_label"));
        let faulty = root
            .read(&format!("{dir}/{prefix}{index}_fault"))
            .is_ok_and(|f| f == "1");
        let state = if asleep {
            State::Asleep
        } else if faulty {
            State::Failed
        } else {
            let Some(state) = root.measure(&source, kind, scale) else {
                continue;
            };
            state
        };
        out.push(Reading {
            id: MetricId::new(format!("hwmon/{key}/{prefix}{index}")),
            device: device(path, chip),
            label: label.clone().unwrap_or_else(|| {
                let n = number(&file);
                format!("{fallback} {n}")
            }),
            kind,
            state,
            origin: origin(SourceKind::Hwmon, &source, Some(chip), label.as_deref()),
        });
    }
}
