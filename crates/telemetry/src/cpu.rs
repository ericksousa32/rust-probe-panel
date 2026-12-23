//! CPU usage from `/proc/stat` deltas and per-CPU frequency from cpufreq.

use crate::reading::{Device, Kind, Reading, State};
use crate::root::{SysRoot, origin};
use model::{MetricId, SourceKind};
use std::collections::HashMap;

const STAT: &str = "proc/stat";

/// Cumulative jiffies of one `cpu` line.
#[derive(Debug, Clone, Copy)]
struct Times {
    total: u64,
    idle: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Cpu {
    previous: HashMap<String, Times>,
}

impl Cpu {
    pub(crate) fn collect(&mut self, root: &SysRoot, out: &mut Vec<Reading>) {
        let Ok(stat) = root.read(STAT) else {
            // A gap must not become one long average afterwards.
            self.previous.clear();
            return;
        };
        let mut current = HashMap::new();
        let mut cpus = Vec::new();
        for line in stat.lines() {
            let mut words = line.split_ascii_whitespace();
            let Some(name) = words.next().filter(|n| n.starts_with("cpu")) else {
                continue;
            };
            // user nice system idle iowait irq softirq steal; guest time is
            // already part of user.
            let values: Vec<u64> = words.take(8).map_while(|w| w.parse().ok()).collect();
            if values.len() < 4 {
                continue;
            }
            let times = Times {
                total: values.iter().sum(),
                idle: values[3] + values.get(4).copied().unwrap_or(0),
            };
            let state = self
                .previous
                .get(name)
                .map_or(State::Pending, |before| usage(*before, times));
            current.insert(name.to_owned(), times);
            let index = &name[3..];
            let (id, label) = if index.is_empty() {
                ("cpu/total/usage".into(), "Total usage".into())
            } else {
                cpus.push(index.to_owned());
                (format!("cpu/{index}/usage"), format!("CPU {index} usage"))
            };
            out.push(reading(
                id,
                label,
                Kind::Usage,
                state,
                SourceKind::Procfs,
                STAT,
            ));
        }
        self.previous = current;
        for index in cpus {
            let path = format!("sys/devices/system/cpu/cpu{index}/cpufreq/scaling_cur_freq");
            if let Some(state) = root.measure(&path, Kind::Frequency, 1e3) {
                out.push(reading(
                    format!("cpu/{index}/frequency"),
                    format!("CPU {index} frequency"),
                    Kind::Frequency,
                    state,
                    SourceKind::Sysfs,
                    &path,
                ));
            }
        }
    }
}

fn usage(before: Times, now: Times) -> State {
    let total = now.total.saturating_sub(before.total);
    if total == 0 {
        return State::Pending;
    }
    // `iowait` may step backwards.
    let idle = now.idle.saturating_sub(before.idle).min(total);
    State::checked(Kind::Usage, (total - idle) as f64 * 100.0 / total as f64)
}

fn reading(
    id: String,
    label: String,
    kind: Kind,
    state: State,
    source: SourceKind,
    path: &str,
) -> Reading {
    Reading {
        id: MetricId::new(id),
        device: Device {
            key: "cpu".into(),
            title: "CPU".into(),
        },
        label,
        kind,
        state,
        origin: origin(source, path, None, None),
    }
}
