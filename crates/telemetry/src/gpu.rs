//! What AMD and Intel GPUs report in sysfs beyond their hwmon chip.

use crate::device::{device, is_suspended, stable_path};
use crate::reading::{Kind, Reading, State};
use crate::root::{SysRoot, origin};
use model::{MetricId, SourceKind};

const CLASS: &str = "sys/class/drm";

/// File (relative to the card), id, label, kind, raw units per unit.
type Attribute = (&'static str, &'static str, &'static str, Kind, f64);

const AMD: [Attribute; 3] = [
    (
        "device/gpu_busy_percent",
        "busy",
        "GPU usage",
        Kind::Usage,
        1.0,
    ),
    (
        "device/mem_busy_percent",
        "memory_busy",
        "Memory controller usage",
        Kind::Usage,
        1.0,
    ),
    (
        "device/mem_info_vram_used",
        "vram_used",
        "VRAM used",
        Kind::Memory,
        1.0,
    ),
];

/// Candidates for the same quantity: the first one present is read.
const INTEL_CLOCK: [&str; 3] = [
    "gt_act_freq_mhz",
    "gt_cur_freq_mhz",
    "device/tile0/gt0/freq0/act_freq",
];

pub(crate) fn collect(root: &SysRoot, out: &mut Vec<Reading>) {
    for card in root.list(CLASS) {
        // Connectors are `card0-DP-1`.
        let Some(index) = card.strip_prefix("card") else {
            continue;
        };
        if index.parse::<u32>().is_err() {
            continue;
        }
        let dir = format!("{CLASS}/{card}");
        let driver = match root.read(&format!("{dir}/device/vendor")).as_deref() {
            Ok("0x1002") => "amdgpu",
            Ok("0x8086") if root.exists(&format!("{dir}/device/tile0")) => "xe",
            Ok("0x8086") => "i915",
            _ => continue,
        };
        let group = device(&stable_path(root, &dir), driver);
        let asleep = is_suspended(root, &dir);
        let mut push = |file: &str, id: &str, label: &str, kind: Kind, scale: f64| {
            let path = format!("{dir}/{file}");
            let state = if !root.exists(&path) {
                return;
            } else if asleep {
                State::Asleep
            } else {
                let Some(state) = root.measure(&path, kind, scale) else {
                    return;
                };
                state
            };
            out.push(Reading {
                id: MetricId::new(format!("gpu/{}/{id}", group.key)),
                device: group.clone(),
                label: label.to_owned(),
                kind,
                state,
                origin: origin(SourceKind::Sysfs, &path, Some(driver), None),
            });
        };
        if driver == "amdgpu" {
            for (file, id, label, kind, scale) in AMD {
                push(file, id, label, kind, scale);
            }
        } else {
            let has_clock = hwmon_has_clock(root, &dir);
            if let Some(file) = INTEL_CLOCK
                .iter()
                .find(|f| !has_clock && root.exists(&format!("{dir}/{f}")))
            {
                push(file, "frequency", "GPU frequency", Kind::Frequency, 1.0);
            }
        }
    }
}

/// Whether the hwmon chip of this card already reports a clock.
fn hwmon_has_clock(root: &SysRoot, dir: &str) -> bool {
    let hwmon = format!("{dir}/device/hwmon");
    root.list(&hwmon)
        .iter()
        .any(|h| root.exists(&format!("{hwmon}/{h}/freq1_input")))
}
