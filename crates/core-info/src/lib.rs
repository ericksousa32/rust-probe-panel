//! Static hardware and software inventory.
//!
//! Stage 1: interface only. The real providers (`/sys`, `/proc`, DMI) arrive
//! in stage 2.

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
