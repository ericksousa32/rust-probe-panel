//! `/sys/class/hwmon`: temperatures, fans, voltages, currents, power and
//! frequencies.

use crate::device::{Identities, Sighting, device, is_suspended, stable_path};
use crate::reading::{Kind, Reading, State};
use crate::root::{SysRoot, number, origin};
use model::{MetricId, SourceKind};
use std::collections::BTreeMap;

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

pub(crate) fn collect(root: &SysRoot, ids: &mut Identities, out: &mut Vec<Reading>) {
    let mut chips = Vec::new();
    let mut found = Vec::new();
    for entry in root.list(CLASS) {
        let dir = format!("{CLASS}/{entry}");
        let Some(inode) = root.inode(&dir) else {
            continue;
        };
        let path = stable_path(root, &dir);
        let channels = channels(root, &dir);
        found.push(Sighting {
            path: path.clone(),
            inode,
            name: root.name(&format!("{dir}/name")),
            mark: {
                let (dir, channels) = (dir.clone(), channels.clone());
                move || mark(root, &dir, &channels)
            },
        });
        chips.push((dir, path, channels));
    }
    for ((dir, path, channels), id) in chips.into_iter().zip(ids.update(found)) {
        let chip = id.name.as_deref().unwrap_or("unknown");
        chip_readings(root, &dir, chip, &path, &id.key, channels, out);
    }
}

/// Value files by channel table index and number. Indices may have gaps;
/// `_input` wins over `_average`.
type Channels = BTreeMap<(usize, u64), String>;

fn channels(root: &SysRoot, dir: &str) -> Channels {
    let mut files = Channels::new();
    for file in root.list(dir) {
        if let Some((table, index, attribute)) = channel(&file)
            && (attribute == "input" || !files.contains_key(&(table, index)))
        {
            files.insert((table, index), file.clone());
        }
    }
    files
}

/// The channels of a chip and their labels.
fn mark(root: &SysRoot, dir: &str, channels: &Channels) -> Option<String> {
    let mut mark = String::new();
    for &(table, index) in channels.keys() {
        let prefix = CHANNELS[table].0;
        let label = root.optional(&format!("{dir}/{prefix}{index}_label"))?;
        mark += &format!("{prefix}{index}={label}\n");
    }
    Some(mark)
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
    files: Channels,
    out: &mut Vec<Reading>,
) {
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
