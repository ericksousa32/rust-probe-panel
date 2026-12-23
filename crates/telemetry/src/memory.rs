//! RAM and swap in use, from `/proc/meminfo`.

use crate::reading::{Device, Kind, Reading, State};
use crate::root::{SysRoot, origin};
use model::{MetricId, SourceKind};

const MEMINFO: &str = "proc/meminfo";

pub(crate) fn collect(root: &SysRoot, out: &mut Vec<Reading>) {
    let Ok(text) = root.read(MEMINFO) else {
        return;
    };
    let bytes = |key: &str| {
        let line = text.lines().find_map(|l| l.strip_prefix(key))?;
        let kib: u64 = line.split_ascii_whitespace().next()?.parse().ok()?;
        kib.checked_mul(1024)
    };
    for (id, name, total_key, free_key) in [
        ("memory/used", "RAM used", "MemTotal:", "MemAvailable:"),
        ("memory/swap_used", "Swap used", "SwapTotal:", "SwapFree:"),
    ] {
        let Some(total) = bytes(total_key).filter(|&t| t > 0) else {
            continue;
        };
        let state = match bytes(free_key).and_then(|free| total.checked_sub(free)) {
            Some(used) => State::checked(Kind::Memory, used as f64),
            None => State::Invalid,
        };
        let gib = total as f64 / f64::from(1 << 30);
        out.push(Reading {
            id: MetricId::new(id),
            device: Device {
                key: "memory".into(),
                title: "Memory".into(),
            },
            label: format!("{name} (of {gib:.1} GiB)"),
            kind: Kind::Memory,
            state,
            origin: origin(SourceKind::Procfs, MEMINFO, None, None),
        });
    }
}
