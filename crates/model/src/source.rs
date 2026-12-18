//! Origem dos dados: todo valor coletado informa de onde veio.

use serde::{Deserialize, Serialize};

/// Tipo de fonte de onde um dado foi lido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Arquivos em `/sys`.
    Sysfs,
    /// Arquivos em `/proc`.
    Procfs,
    /// Sensores `hwmon` (subconjunto de `/sys/class/hwmon`).
    Hwmon,
    /// Tabelas DMI/SMBIOS (podem exigir privilégio).
    Dmi,
    /// Chamadas `ioctl` ou APIs do kernel.
    Ioctl,
    /// Biblioteca ou backend de fornecedor (ex.: NVML).
    VendorLibrary,
    /// Saída de comando externo (último recurso).
    Command,
    /// Dado de exemplo, nunca coletado de verdade.
    Mock,
}

/// Origem concreta de um dado: tipo de fonte e caminho/identificador.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DataSource {
    pub kind: SourceKind,
    /// Caminho ou identificador (ex.: `/sys/class/hwmon/hwmon2/temp1_input`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<String>,
}

impl DataSource {
    pub fn new(kind: SourceKind, locator: impl Into<String>) -> Self {
        Self {
            kind,
            locator: Some(locator.into()),
        }
    }

    pub fn kind_only(kind: SourceKind) -> Self {
        Self {
            kind,
            locator: None,
        }
    }

    /// Fonte de dados de exemplo.
    pub fn mock() -> Self {
        Self::kind_only(SourceKind::Mock)
    }

    pub fn is_mock(&self) -> bool {
        self.kind == SourceKind::Mock
    }
}

/// Valor acompanhado da sua origem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sourced<T> {
    pub value: T,
    pub source: DataSource,
}

impl<T> Sourced<T> {
    pub fn new(value: T, source: DataSource) -> Self {
        Self { value, source }
    }
}

/// Campo de inventário: `None` quando a fonte não existe ou não pôde ser lida.
pub type Field<T> = Option<Sourced<T>>;

/// Atalho para construir um [`Field`] preenchido.
pub fn field<T>(value: T, source: DataSource) -> Field<T> {
    Some(Sourced::new(value, source))
}
