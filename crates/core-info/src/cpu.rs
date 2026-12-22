//! CPU model, topology, caches and frequency policy.

use crate::sysroot::{SysRoot, non_empty, source};
use crate::{InventoryError, InventoryProvider, InventorySection, io_error, parse_error};
use model::inventory::{CacheKind, CpuCache, CpuInfo};
use model::{Field, Inventory, field};
use std::collections::{BTreeMap, BTreeSet};

const CPUS: &str = "sys/devices/system/cpu";
const CPUINFO: &str = "proc/cpuinfo";

/// Reads `/proc/cpuinfo` and `/sys/devices/system/cpu`.
pub struct CpuProvider {
    root: SysRoot,
}

impl CpuProvider {
    pub fn new(root: SysRoot) -> Self {
        Self { root }
    }
}

/// One logical processor.
struct Logical {
    id: u32,
    package: u32,
    /// `(die, core)`, unique within a package.
    core: Option<(u32, u32)>,
}

/// `key: value` pairs of each `/proc/cpuinfo` block, by processor number.
fn parse_cpuinfo(text: &str) -> BTreeMap<u32, BTreeMap<&str, &str>> {
    let mut processors = BTreeMap::new();
    for block in text.split("\n\n") {
        let pairs: BTreeMap<&str, &str> = block
            .lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        if let Some(id) = pairs.get("processor").and_then(|v| v.parse().ok()) {
            processors.insert(id, pairs);
        }
    }
    processors
}

/// `0-3,8,10-11`. Ranges are capped so malformed input cannot exhaust memory.
fn parse_cpu_list(text: &str) -> Option<BTreeSet<u32>> {
    let mut cpus = BTreeSet::new();
    for part in text.split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let from: u32 = from.trim().parse().ok()?;
        let to: u32 = to.trim().parse().ok()?;
        if to < from || to - from > 8192 {
            return None;
        }
        cpus.extend(from..=to);
    }
    Some(cpus)
}

/// `32K`, `25600K`, `32M` to KiB.
fn parse_size_kib(text: &str) -> Option<u64> {
    let (number, factor) = match text.strip_suffix('K') {
        Some(n) => (n, 1),
        None => (text.strip_suffix('M')?, 1024),
    };
    number.parse::<u64>().ok()?.checked_mul(factor)
}

fn khz_to_mhz(text: &str) -> Option<f64> {
    let khz: u64 = text.parse().ok()?;
    (khz > 0).then(|| khz as f64 / 1000.0)
}

impl CpuProvider {
    fn logical_cpus(
        &self,
        cpuinfo: &BTreeMap<u32, BTreeMap<&str, &str>>,
        failure: &mut Option<InventoryError>,
    ) -> Vec<Logical> {
        let number = |path: String| self.root.text(&path)?.parse::<i64>().ok();
        // Offline processors have no topology directory and are skipped.
        let from_sysfs: Vec<Logical> = self
            .root
            .list_or_note(CPUS, failure)
            .iter()
            .filter_map(|name| {
                let id: u32 = name.strip_prefix("cpu")?.parse().ok()?;
                let topology = format!("{CPUS}/{name}/topology");
                // Some platforms report -1 for "single package".
                let package = number(format!("{topology}/physical_package_id"))?.max(0);
                let die = number(format!("{topology}/die_id")).unwrap_or(0).max(0);
                let core = number(format!("{topology}/core_id"))
                    .and_then(|core| Some((u32::try_from(die).ok()?, u32::try_from(core).ok()?)));
                Some(Logical {
                    id,
                    package: u32::try_from(package).ok()?,
                    core,
                })
            })
            .collect();
        if !from_sysfs.is_empty() {
            return from_sysfs;
        }
        cpuinfo
            .iter()
            .map(|(&id, info)| {
                let number = |key: &str| info.get(key).and_then(|v| v.parse::<u32>().ok());
                Logical {
                    id,
                    package: number("physical id").unwrap_or(0),
                    core: number("core id").map(|core| (0, core)),
                }
            })
            .collect()
    }

    fn caches(&self, cpus: &[&Logical], failure: &mut Option<InventoryError>) -> Vec<CpuCache> {
        // A cache shared by several processors shows up under each of them.
        let mut unique = BTreeMap::new();
        for cpu in cpus {
            let dir = format!("{CPUS}/cpu{}/cache", cpu.id);
            for index in self.root.list_or_note(&dir, failure) {
                if !index.starts_with("index") {
                    continue;
                }
                let read = |name: &str| self.root.text(&format!("{dir}/{index}/{name}"));
                let entry = (|| {
                    let level: u8 = read("level")?.parse().ok()?;
                    let kind = match read("type")?.as_str() {
                        "Data" => 0u8,
                        "Instruction" => 1,
                        "Unified" => 2,
                        _ => return None,
                    };
                    let size = parse_size_kib(&read("size")?)?;
                    let shared = read("shared_cpu_list").unwrap_or_else(|| cpu.id.to_string());
                    Some(((level, kind, shared), size))
                })();
                if let Some((key, size)) = entry {
                    unique.insert(key, size);
                }
            }
        }
        let mut grouped: BTreeMap<(u8, u8, u64), u32> = BTreeMap::new();
        for ((level, kind, _), size) in unique {
            *grouped.entry((level, kind, size)).or_default() += 1;
        }
        grouped
            .into_iter()
            .map(|((level, kind, size_kib), instances)| CpuCache {
                level,
                kind: match kind {
                    0 => CacheKind::Data,
                    1 => CacheKind::Instruction,
                    _ => CacheKind::Unified,
                },
                size_kib,
                instances,
            })
            .collect()
    }

    /// Highest value of a per-processor file across the package.
    fn highest(&self, cpus: &[&Logical], file: &str, parse: fn(&str) -> Option<f64>) -> Field<f64> {
        let mut best: Field<f64> = Field::Absent;
        for cpu in cpus {
            let value = self
                .root
                .field(&format!("{CPUS}/cpu{}/{file}", cpu.id), parse);
            let better = match (&value, &best) {
                (Field::Present(new), Field::Present(old)) => new.value > old.value,
                (Field::Present(_), _) => true,
                (Field::Restricted { .. }, Field::Absent) => true,
                _ => false,
            };
            if better {
                best = value;
            }
        }
        best
    }

    /// Distinct values of a per-processor text file, joined.
    fn distinct(&self, cpus: &[&Logical], file: &str) -> Field<String> {
        let mut values = BTreeSet::new();
        let mut first = None;
        for cpu in cpus {
            match self.root.string(&format!("{CPUS}/cpu{}/{file}", cpu.id)) {
                Field::Present(s) => {
                    first.get_or_insert(s.source);
                    values.insert(s.value);
                }
                denied @ Field::Restricted { .. } => return denied,
                Field::Absent => {}
            }
        }
        match first {
            Some(source) => field(values.into_iter().collect::<Vec<_>>().join(", "), source),
            None => Field::Absent,
        }
    }

    /// Cores of this package that belong to the hybrid core type `kind`.
    fn hybrid_cores(&self, cpus: &[&Logical], kind: &str) -> Field<u32> {
        let path = format!("sys/devices/{kind}/cpus");
        let Some(set) = self.root.text(&path).and_then(|t| parse_cpu_list(&t)) else {
            return Field::Absent;
        };
        let cores: BTreeSet<_> = cpus
            .iter()
            .filter(|c| set.contains(&c.id))
            .filter_map(|c| c.core)
            .collect();
        match u32::try_from(cores.len()) {
            Ok(n) if n > 0 => field(n, source(&path)),
            _ => Field::Absent,
        }
    }
}

impl InventoryProvider for CpuProvider {
    fn name(&self) -> &str {
        "cpu"
    }

    fn sections(&self) -> &[InventorySection] {
        &[InventorySection::Cpu]
    }

    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
        let cpuinfo_text = self.root.read(CPUINFO);
        let cpuinfo = parse_cpuinfo(cpuinfo_text.as_deref().unwrap_or(""));
        let mut failure = None;
        let logical = self.logical_cpus(&cpuinfo, &mut failure);

        let mut packages: BTreeMap<u32, Vec<&Logical>> = BTreeMap::new();
        for cpu in &logical {
            packages.entry(cpu.package).or_default().push(cpu);
        }

        for cpus in packages.values() {
            let info = |keys: &[&str]| -> Field<String> {
                let value = cpus
                    .iter()
                    .filter_map(|c| cpuinfo.get(&c.id))
                    .find_map(|info| keys.iter().find_map(|k| info.get(k)));
                match value.and_then(|v| non_empty(v)) {
                    Some(v) => field(v, source(CPUINFO)),
                    None => Field::Absent,
                }
            };
            let cores: Option<BTreeSet<_>> = cpus.iter().map(|c| c.core).collect();
            let count = |n: usize| match u32::try_from(n) {
                Ok(n) => field(n, source(CPUS)),
                Err(_) => Field::Absent,
            };
            // `base_frequency` is Intel; AMD exposes the CPPC nominal clock (MHz).
            let mut base_mhz = self.highest(cpus, "cpufreq/base_frequency", khz_to_mhz);
            if base_mhz.is_absent() {
                base_mhz = self.highest(cpus, "acpi_cppc/nominal_freq", |t| {
                    t.parse::<u32>().ok().filter(|&m| m > 0).map(f64::from)
                });
            }
            let flags = info(&["flags", "Features"]);
            inventory.cpus.push(CpuInfo {
                vendor: info(&["vendor_id", "CPU implementer"]),
                model_name: info(&["model name", "cpu model"]),
                physical_cores: cores.map_or(Field::Absent, |c| count(c.len())),
                logical_cores: count(cpus.len()),
                performance_cores: self.hybrid_cores(cpus, "cpu_core"),
                efficiency_cores: self.hybrid_cores(cpus, "cpu_atom"),
                base_mhz,
                max_mhz: self.highest(cpus, "cpufreq/cpuinfo_max_freq", khz_to_mhz),
                caches: self.caches(cpus, &mut failure),
                flags: match flags {
                    Field::Present(s) => field(
                        s.value.split_whitespace().map(str::to_owned).collect(),
                        s.source,
                    ),
                    _ => Field::Absent,
                },
                governor: self.distinct(cpus, "cpufreq/scaling_governor"),
                energy_perf_preference: self
                    .distinct(cpus, "cpufreq/energy_performance_preference"),
            });
        }

        match cpuinfo_text {
            Err(e) => Err(io_error(CPUINFO, e)),
            Ok(_) if cpuinfo.is_empty() => Err(parse_error(CPUINFO, "no processor entries")),
            Ok(_) => failure.map_or(Ok(()), Err),
        }
    }
}
