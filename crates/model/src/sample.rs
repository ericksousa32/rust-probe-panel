//! Time-series samples produced by the telemetry engine.

use crate::source::DataSource;
use crate::time::UnixMillis;
use serde::{Deserialize, Serialize};

/// Stable metric identifier (e.g. `cpu.package.temp`).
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

/// Unit of a sample.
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
    /// Unit not covered above, with the symbol reported by the source.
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

/// Which physical/logical sensor the sample came from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SensorOrigin {
    pub source: DataSource,
    /// Chip or driver (e.g. `k10temp`, `nct6798`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip: Option<String>,
    /// Label reported by the source (e.g. `Tctl`), before aliases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// One metric reading at a point in time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub metric: MetricId,
    pub value: f64,
    pub unit: Unit,
    pub timestamp: UnixMillis,
    pub origin: SensorOrigin,
}
