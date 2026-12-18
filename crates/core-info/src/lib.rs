//! Inventário estático de hardware e software.
//!
//! Etapa 1: apenas a interface. Os provedores reais (`/sys`, `/proc`, DMI)
//! chegam na Etapa 2.

use model::Inventory;
use std::path::PathBuf;

/// Erros de coleta de inventário.
#[derive(Debug, thiserror::Error)]
pub enum InventoryError {
    #[error("falha de E/S ao ler {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("sem permissão para ler {path} (requer helper privilegiado)")]
    PermissionDenied { path: PathBuf },
    #[error("formato inesperado em {path}: {detail}")]
    Parse { path: PathBuf, detail: String },
    #[error("não suportado neste sistema: {0}")]
    Unsupported(String),
}

/// Seção do inventário que um provedor preenche.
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

/// Fonte de uma ou mais seções do inventário.
///
/// Cada provedor preenche apenas o que sabe ler e deixa o resto intocado,
/// para que uma fonte ausente não impeça as demais.
pub trait InventoryProvider: Send {
    /// Nome para logs e diagnóstico (ex.: `sysfs-cpu`).
    fn name(&self) -> &str;

    /// Seções que este provedor tenta preencher.
    fn sections(&self) -> &[InventorySection];

    /// Preenche `inventory` com os dados disponíveis.
    fn collect(&self, inventory: &mut Inventory) -> Result<(), InventoryError>;
}

/// Falha de um provedor, preservada para exibição na UI.
#[derive(Debug)]
pub struct ProviderFailure {
    pub provider: String,
    pub error: InventoryError,
}

/// Executa todos os provedores em ordem; falhas individuais não abortam a
/// coleta e são devolvidas junto com o inventário parcial.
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
