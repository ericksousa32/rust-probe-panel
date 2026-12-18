//! Benchmark and stress test results.

use crate::sample::{MetricId, Unit};
use crate::time::UnixMillis;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestKind {
    Benchmark,
    Stress,
}

/// State of a test. `Aborted` means an automatic stop (watchdog, thermal
/// limit, low memory), as opposed to `Cancelled` by the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TestStatus {
    Pending,
    Running,
    Passed,
    Failed { reason: String },
    Cancelled,
    Aborted { reason: String },
}

impl TestStatus {
    pub fn is_finished(&self) -> bool {
        !matches!(self, TestStatus::Pending | TestStatus::Running)
    }
}

/// Test parameter value.
///
/// Serialized without a tag (`untagged`), which has known limits:
/// - integers above `i64::MAX` (e.g. large `u64`) do not fit in `Int` and
///   come back from JSON as `Float`, losing precision;
/// - an integer-valued `Float` hand-written without a decimal point (`2`) is
///   read as `Int`; what this crate serializes (`2.0`) comes back as `Float`;
/// - `NaN` and infinities do not exist in JSON (`serde_json` writes `null`,
///   which does not read back as a `ParamValue`). Code creating parameters in
///   stages 4/5 must reject non-finite values before storing the result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParamValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

/// Aggregated statistics of a metric measured during the test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Statistics {
    pub metric: MetricId,
    pub unit: Unit,
    pub count: u64,
    pub mean: f64,
    pub min: f64,
    pub max: f64,
    pub std_dev: f64,
    #[serde(default)]
    pub p50: Option<f64>,
    #[serde(default)]
    pub p95: Option<f64>,
    #[serde(default)]
    pub p99: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

/// Event recorded during the test (phase start, throttling, memory
/// verification error, automatic stop...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestEvent {
    pub timestamp: UnixMillis,
    pub severity: Severity,
    /// Stable code for filtering (e.g. `thermal_limit`).
    pub code: String,
    pub message: String,
}

/// Result of a benchmark or stress run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestResult {
    /// Stable test identifier (e.g. `bench.memory.bandwidth`).
    pub id: String,
    pub name: String,
    pub kind: TestKind,
    #[serde(default)]
    pub parameters: BTreeMap<String, ParamValue>,
    pub started_at: UnixMillis,
    #[serde(default)]
    pub finished_at: Option<UnixMillis>,
    pub status: TestStatus,
    #[serde(default)]
    pub statistics: Vec<Statistics>,
    #[serde(default)]
    pub events: Vec<TestEvent>,
}
