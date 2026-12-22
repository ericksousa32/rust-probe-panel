//! Static hardware and software inventory.
//!
//! Providers read `/sys`, `/proc` and a few well-known files without elevated
//! privileges and without running commands. Data that needs root is reported
//! as restricted rather than missing.

mod board;
mod cpu;
mod gpu;
mod memory;
mod network;
mod os;
mod pci;
mod storage;
mod sysroot;

pub use board::BoardProvider;
pub use cpu::CpuProvider;
pub use gpu::GpuProvider;
pub use memory::MemoryProvider;
pub use network::NetworkProvider;
pub use os::{OsProvider, Session};
pub use storage::StorageProvider;
pub use sysroot::SysRoot;

use model::Inventory;
use std::path::PathBuf;

/// Inventory collection errors.
#[derive(Debug, thiserror::Error)]
pub enum InventoryError {
    #[error("I/O error reading {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("permission denied reading {path} (requires the privileged helper)")]
    PermissionDenied { path: PathBuf },
    #[error("unexpected format in {path}: {detail}")]
    Parse { path: PathBuf, detail: String },
    #[error("not supported on this system: {0}")]
    Unsupported(String),
}

/// Error for a path relative to the system root.
fn io_error(path: &str, source: std::io::Error) -> InventoryError {
    let path = PathBuf::from("/").join(path);
    if source.kind() == std::io::ErrorKind::PermissionDenied {
        InventoryError::PermissionDenied { path }
    } else {
        InventoryError::Io { path, source }
    }
}

fn parse_error(path: &str, detail: &str) -> InventoryError {
    InventoryError::Parse {
        path: PathBuf::from("/").join(path),
        detail: detail.to_owned(),
    }
}

/// Inventory section a provider fills in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InventorySection {
    Cpu,
    Memory,
    Board,
    Storage,
    Gpu,
    Network,
    Os,
}

/// Source of one or more inventory sections.
///
/// Each provider fills in only what it can read and leaves the rest untouched,
/// so a missing source does not block the others.
pub trait InventoryProvider: Send {
    /// Name for logs and diagnostics (e.g. `sysfs-cpu`).
    fn name(&self) -> &str;

    /// Sections this provider tries to fill in.
    fn sections(&self) -> &[InventorySection];

    /// Fills `inventory` with the available data.
    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError>;
}

/// A provider failure, kept for display in the UI.
#[derive(Debug)]
pub struct ProviderFailure {
    pub provider: String,
    pub error: InventoryError,
}

/// Every provider, reading from `root` with the given session variables.
pub fn providers(root: &SysRoot, session: Session) -> Vec<Box<dyn InventoryProvider>> {
    vec![
        Box::new(CpuProvider::new(root.clone())),
        Box::new(MemoryProvider::new(root.clone())),
        Box::new(BoardProvider::new(root.clone())),
        Box::new(StorageProvider::new(root.clone())),
        Box::new(GpuProvider::new(root.clone())),
        Box::new(NetworkProvider::new(root.clone())),
        Box::new(OsProvider::new(root.clone(), session)),
    ]
}

/// Runs every provider in order; individual failures do not abort the
/// collection and are returned along with the partial inventory.
pub fn collect_all(providers: &[Box<dyn InventoryProvider>]) -> (Inventory, Vec<ProviderFailure>) {
    let mut inventory = Inventory::default();
    let mut failures = Vec::new();
    for provider in providers {
        if let Err(error) = provider.collect(&mut inventory) {
            failures.push(ProviderFailure {
                provider: provider.name().to_owned(),
                error,
            });
        }
    }
    (inventory, failures)
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod scenarios;

#[cfg(test)]
mod tests {
    use super::*;
    use model::inventory::OsInfo;

    struct Works;
    struct Fails;

    impl InventoryProvider for Works {
        fn name(&self) -> &str {
            "ok"
        }
        fn sections(&self) -> &[InventorySection] {
            &[InventorySection::Os]
        }
        fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError> {
            inventory.os = Some(OsInfo::default());
            Ok(())
        }
    }

    impl InventoryProvider for Fails {
        fn name(&self) -> &str {
            "fails"
        }
        fn sections(&self) -> &[InventorySection] {
            &[InventorySection::Board]
        }
        fn collect(&self, _: &mut Inventory) -> Result<(), InventoryError> {
            Err(InventoryError::PermissionDenied {
                path: "/sys/firmware/dmi/tables".into(),
            })
        }
    }

    #[test]
    fn failing_provider_does_not_abort_collection() {
        let providers: Vec<Box<dyn InventoryProvider>> = vec![Box::new(Fails), Box::new(Works)];
        let (inventory, failures) = collect_all(&providers);
        assert!(inventory.os.is_some());
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].provider, "fails");
    }
}
