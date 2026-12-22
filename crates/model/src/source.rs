//! Data provenance: every collected value records where it came from.

use serde::{Deserialize, Serialize};

/// Kind of source a value was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Files under `/sys`.
    Sysfs,
    /// Files under `/proc`.
    Procfs,
    /// `hwmon` sensors (subset of `/sys/class/hwmon`).
    Hwmon,
    /// DMI/SMBIOS tables (may require privileges).
    Dmi,
    /// `ioctl` calls or kernel APIs.
    Ioctl,
    /// Vendor library or backend (e.g. NVML).
    VendorLibrary,
    /// Output of an external command (last resort).
    Command,
    /// Other system files (e.g. `/etc/os-release`, library names).
    File,
    /// Session environment variables.
    Environment,
    /// Sample data, never actually collected.
    Mock,
}

/// Concrete origin of a value: source kind plus path/identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DataSource {
    pub kind: SourceKind,
    /// Path or identifier (e.g. `/sys/class/hwmon/hwmon2/temp1_input`).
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

    /// Sample-data source.
    pub fn mock() -> Self {
        Self::kind_only(SourceKind::Mock)
    }

    pub fn is_mock(&self) -> bool {
        self.kind == SourceKind::Mock
    }
}

/// A value together with its origin.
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

/// Inventory field.
///
/// "Not there" and "not allowed to read it" are different answers: only the
/// second one can be solved by elevating privileges.
///
/// JSON: a value is `{"value": .., "source": ..}`, an absent field is `null`
/// and a restricted one is `{"restricted": <source that denied access>}`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Field<T> {
    /// The value was read.
    Present(Sourced<T>),
    /// The source exists but reading it needs elevated privileges.
    Restricted { restricted: DataSource },
    /// No source, unsupported on this system, or unreadable content.
    #[default]
    Absent,
}

impl<T> Field<T> {
    pub fn restricted(source: DataSource) -> Self {
        Self::Restricted { restricted: source }
    }

    pub fn sourced(&self) -> Option<&Sourced<T>> {
        match self {
            Self::Present(sourced) => Some(sourced),
            _ => None,
        }
    }

    pub fn value(&self) -> Option<&T> {
        self.sourced().map(|s| &s.value)
    }

    pub fn is_present(&self) -> bool {
        matches!(self, Self::Present(_))
    }

    pub fn is_restricted(&self) -> bool {
        matches!(self, Self::Restricted { .. })
    }

    pub fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }
}

/// Shorthand to build a populated [`Field`].
pub fn field<T>(value: T, source: DataSource) -> Field<T> {
    Field::Present(Sourced::new(value, source))
}
