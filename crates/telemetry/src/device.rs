//! Identity of the physical device behind a sysfs entry.

use crate::reading::Device;
use crate::root::SysRoot;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Path of the device behind `class_dir`, without the parts the kernel numbers
/// in probe order (`hwmon3`, `nvme0`, `phy1`), so it survives renumbering.
pub(crate) fn stable_path(root: &SysRoot, class_dir: &str) -> String {
    let path = root
        .resolve(&format!("{class_dir}/device"))
        .or_else(|| root.resolve(class_dir))
        .unwrap_or_else(|| class_dir.to_owned());
    strip_numbered(&path)
}

pub(crate) fn strip_numbered(path: &str) -> String {
    let mut parts: Vec<&str> = path.split('/').collect();
    while let [.., parent, last] = parts[..] {
        let numbered = last
            .strip_prefix(parent)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !(numbered || parent == "ieee80211") {
            break;
        }
        parts.truncate(parts.len() - 2);
    }
    // HID devices end in a counter that grows on every replug.
    parts
        .into_iter()
        .map(|p| match p.rsplit_once('.') {
            Some((id, _)) if id.len() == 14 && id.matches(':').count() == 2 => id,
            _ => p,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Group of the sensors of `chip` (or driver) on the device at `path`.
pub(crate) fn device(path: &str, chip: &str) -> Device {
    let name = path.rsplit('/').next().unwrap_or_default();
    let is_virtual = path.contains("/virtual/") || path.contains("/class/");
    Device {
        key: format!("{path}|{chip}"),
        title: if is_virtual || name.is_empty() {
            chip.to_owned()
        } else {
            format!("{chip} · {name}")
        },
    }
}

/// What one collection sees of a chip or zone.
pub(crate) struct Sighting<F> {
    /// Stable path of the device behind it; empty for thermal zones.
    pub path: String,
    /// Inode of its sysfs directory: the kernel object.
    pub inode: u64,
    /// Chip name or zone type; `None` when it cannot be read.
    pub name: Option<String>,
    /// What it says about itself; `None` when part of that cannot be read.
    /// Only asked of objects not seen in the previous collection.
    pub mark: F,
}

/// Identity of one sighting.
#[derive(Debug, Clone)]
pub(crate) struct Identity {
    pub key: String,
    /// Last name that could be read.
    pub name: Option<String>,
}

#[derive(Debug, Clone)]
struct Known {
    name: Option<String>,
    base: String,
}

/// Identities decided once per kernel object, so that nothing read later (a
/// failed read, a channel that comes or goes) changes them.
///
/// The base of a key is the name, path and fingerprint of the object. When
/// that cannot be told completely, or two objects share it, the key also
/// carries the inode: a renumbered or replugged sensor then starts a new
/// history instead of continuing another one's. A base that has had twins
/// stays that way, so a lone survivor never takes over what was recorded
/// before its twin appeared.
#[derive(Debug, Default)]
pub(crate) struct Identities {
    /// Only objects of the latest collection, so hotplug does not pile up.
    known: HashMap<(String, u64), Known>,
    twins: HashSet<String>,
}

impl Identities {
    #[cfg(test)]
    pub(crate) fn cached(&self) -> usize {
        self.known.len()
    }

    /// One identity for each sighting of one collection.
    pub(crate) fn update<F>(&mut self, found: Vec<Sighting<F>>) -> Vec<Identity>
    where
        F: FnOnce() -> Option<String>,
    {
        let mut next = HashMap::new();
        let mut current = Vec::new();
        for sighting in found {
            let id = (sighting.path, sighting.inode);
            let known = self.known.remove(&id).filter(|k| {
                // Another readable name means the inode was reused.
                k.name.is_none() || sighting.name.is_none() || k.name == sighting.name
            });
            let known = match known {
                Some(mut known) => {
                    known.name = sighting.name.or(known.name);
                    known
                }
                None => {
                    let (path, inode) = &id;
                    let base = match (&sighting.name, (sighting.mark)()) {
                        (Some(name), Some(mark)) => {
                            format!("{name}@{path}~{}", fingerprint(&mark))
                        }
                        (name, _) => {
                            let name = name.as_deref().unwrap_or("unknown");
                            format!("{name}@{path}+{inode}")
                        }
                    };
                    Known {
                        name: sighting.name,
                        base,
                    }
                }
            };
            current.push((id.1, known.clone()));
            next.insert(id, known);
        }
        self.known = next;
        let mut count: HashMap<&str, u32> = HashMap::new();
        for (_, known) in &current {
            *count.entry(&known.base).or_default() += 1;
        }
        for (base, n) in count {
            if n > 1 {
                self.twins.insert(base.to_owned());
            }
        }
        current
            .into_iter()
            .map(|(inode, Known { name, base })| {
                let key = if self.twins.contains(&base) {
                    format!("{base}+{inode}")
                } else {
                    base
                };
                Identity { key, name }
            })
            .collect()
    }
}

/// Short digest, to keep identities readable.
fn fingerprint(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:08x}", hasher.finish() as u32)
}

/// A suspended GPU would be woken up (and drain power) by reading it.
pub(crate) fn is_suspended(root: &SysRoot, class_dir: &str) -> bool {
    root.read(&format!("{class_dir}/device/power/runtime_status"))
        .is_ok_and(|s| s == "suspended")
}

#[cfg(test)]
mod tests {
    use super::strip_numbered;

    #[test]
    fn probe_order_numbers_are_left_out_of_the_identity() {
        for (path, expected) in [
            (
                "sys/devices/pci/0000:01:00.0/nvme/nvme1",
                "sys/devices/pci/0000:01:00.0",
            ),
            (
                "sys/devices/pci/0000:00:14.3/ieee80211/phy2",
                "sys/devices/pci/0000:00:14.3",
            ),
            (
                "sys/devices/platform/coretemp.0/hwmon/hwmon7",
                "sys/devices/platform/coretemp.0",
            ),
            (
                "sys/devices/usb1/0003:046D:C52B.0009",
                "sys/devices/usb1/0003:046D:C52B",
            ),
        ] {
            assert_eq!(strip_numbered(path), expected);
        }
    }
}
