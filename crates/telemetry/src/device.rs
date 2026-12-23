//! Identity of the physical device behind a sysfs entry.

use crate::reading::Device;
use crate::root::SysRoot;

/// Path of the device behind `class_dir`, without the parts the kernel numbers
/// in probe order (`hwmon3`, `nvme0`, `phy1`), so it survives renumbering.
pub(crate) fn stable_path(root: &SysRoot, class_dir: &str) -> String {
    let path = root
        .resolve(&format!("{class_dir}/device"))
        .or_else(|| root.resolve(class_dir))
        .unwrap_or_else(|| class_dir.to_owned());
    strip_numbered(&path)
}

fn strip_numbered(path: &str) -> String {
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
