//! Amostras temporais produzidas pelo motor de telemetria.

use crate::source::DataSource;
use crate::time::UnixMillis;
use serde::{Deserialize, Serialize};

/// Identificador estável de métrica (ex.: `cpu.package.temp`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MetricId(pub String);

impl MetricId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Unidade de uma amostra.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Celsius,
    Megahertz,
    Volt,
    Watt,
    Ampere,
    Rpm,
    Percent,
    Bytes,
    BytesPerSecond,
    /// Unidade não prevista, com o símbolo informado pela fonte.
    Other(String),
}

impl Unit {
    pub fn symbol(&self) -> &str {
        match self {
            Unit::Celsius => "°C",
            Unit::Megahertz => "MHz",
            Unit::Volt => "V",
            Unit::Watt => "W",
            Unit::Ampere => "A",
            Unit::Rpm => "RPM",
            Unit::Percent => "%",
            Unit::Bytes => "B",
            Unit::BytesPerSecond => "B/s",
            Unit::Other(symbol) => symbol,
        }
    }
}

/// De qual sensor físico/lógico a amostra veio.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SensorOrigin {
    pub source: DataSource,
    /// Chip ou driver (ex.: `k10temp`, `nct6798`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip: Option<String>,
    /// Rótulo informado pela fonte (ex.: `Tctl`), antes de aliases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Uma leitura de métrica em um instante.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub metric: MetricId,
    pub value: f64,
    pub unit: Unit,
    pub timestamp: UnixMillis,
    pub origin: SensorOrigin,
}
