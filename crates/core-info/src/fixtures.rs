//! Fake system trees. Every identifier in here is made up.

use crate::{ProviderFailure, Session, SysRoot, collect_all, providers};
use model::Inventory;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Temporary directory laid out like `/`, removed on drop.
pub(crate) struct Fixture(PathBuf);

impl Fixture {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("probe-fixture-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub(crate) fn root(&self) -> SysRoot {
        SysRoot::new(&self.0)
    }

    pub(crate) fn write(&self, path: &str, content: &str) -> &Self {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
        self
    }

    pub(crate) fn dir(&self, path: &str) -> &Self {
        fs::create_dir_all(self.0.join(path)).unwrap();
        self
    }

    /// Symlink at `path` to `target`, which is relative to the root.
    pub(crate) fn link(&self, path: &str, target: &str) -> &Self {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::create_dir_all(self.0.join(target)).unwrap();
        symlink(self.0.join(target), path).unwrap();
        self
    }

    /// Logical processor with its topology and `/proc/cpuinfo` block.
    pub(crate) fn cpu(&self, id: u32, package: u32, core: u32) -> &Self {
        let dir = format!("sys/devices/system/cpu/cpu{id}/topology");
        self.write(&format!("{dir}/physical_package_id"), &package.to_string())
            .write(&format!("{dir}/core_id"), &core.to_string())
    }

    pub(crate) fn cpuinfo(&self, count: u32, vendor: &str, model: &str) -> &Self {
        let text: String = (0..count)
            .map(|i| {
                format!(
                    "processor\t: {i}\nvendor_id\t: {vendor}\nmodel name\t: {model}\n\
                     flags\t\t: fpu sse2 avx2\n\n"
                )
            })
            .collect();
        self.write("proc/cpuinfo", &text)
    }

    pub(crate) fn cache(&self, cpu: u32, index: u32, spec: (u8, &str, &str, &str)) -> &Self {
        let (level, kind, size, shared) = spec;
        let dir = format!("sys/devices/system/cpu/cpu{cpu}/cache/index{index}");
        self.write(&format!("{dir}/level"), &level.to_string())
            .write(&format!("{dir}/type"), kind)
            .write(&format!("{dir}/size"), size)
            .write(&format!("{dir}/shared_cpu_list"), shared)
    }

    /// PCI device at `path`, also listed under `/sys/bus/pci/devices`.
    pub(crate) fn pci(&self, path: &str, class: &str, vendor: &str, device: &str) -> &Self {
        let address = path.rsplit('/').next().unwrap();
        self.write(&format!("{path}/class"), class)
            .write(&format!("{path}/vendor"), vendor)
            .write(&format!("{path}/device"), device)
            .link(&format!("sys/bus/pci/devices/{address}"), path)
    }

    pub(crate) fn collect(&self) -> (Inventory, Vec<ProviderFailure>) {
        collect_from(&self.root(), Session::default())
    }
}

pub(crate) fn collect_from(root: &SysRoot, session: Session) -> (Inventory, Vec<ProviderFailure>) {
    collect_all(&providers(root, session))
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
