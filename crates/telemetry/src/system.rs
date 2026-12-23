//! All real collectors as one.

use crate::device::Identities;
use crate::reading::Reading;
use crate::root::SysRoot;
use crate::{Collector, TelemetryError, cpu, gpu, hwmon, memory, thermal};
use std::collections::HashSet;

/// Reads every sensor available without privileges. A source that fails only
/// loses its own readings.
#[derive(Debug)]
pub struct SystemCollector {
    root: SysRoot,
    cpu: cpu::Cpu,
    chips: Identities,
    zones: Identities,
    /// Zone types that more than one zone has had.
    repeated_zones: HashSet<String>,
}

impl SystemCollector {
    pub fn new(root: SysRoot) -> Self {
        Self {
            root,
            cpu: cpu::Cpu::default(),
            chips: Identities::default(),
            zones: Identities::default(),
            repeated_zones: HashSet::new(),
        }
    }
}

#[cfg(test)]
impl SystemCollector {
    /// Identities kept for the chips and zones.
    pub(crate) fn cached(&self) -> usize {
        self.chips.cached() + self.zones.cached()
    }
}

impl Collector for SystemCollector {
    fn name(&self) -> &str {
        "system"
    }

    fn poll(&mut self) -> Result<Vec<Reading>, TelemetryError> {
        let root = &self.root;
        if !root.exists("sys") && !root.exists("proc") {
            return Err(TelemetryError::Unavailable("no /sys or /proc".into()));
        }
        let mut out = Vec::new();
        self.cpu.collect(root, &mut out);
        memory::collect(root, &mut out);
        let start = out.len();
        hwmon::collect(root, &mut self.chips, &mut out);
        let from_hwmon = out[start..].to_vec();
        gpu::collect(root, &mut out);
        thermal::collect(
            root,
            &from_hwmon,
            &mut self.zones,
            &mut self.repeated_zones,
            &mut out,
        );
        Ok(out)
    }
}
