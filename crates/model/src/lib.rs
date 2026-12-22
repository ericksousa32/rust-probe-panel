//! Shared data model for rust-probe-panel.
//!
//! This crate only holds `serde` types and primitives with no system
//! dependencies. It sits at the bottom of the dependency graph so the engines
//! (`core-info`, `telemetry`, `bench`, `stress`) produce data in the same
//! format that `report` exports and `ui` displays, without any engine
//! depending on another.

pub mod cancel;
pub mod inventory;
pub mod privileged;
pub mod report;
pub mod sample;
pub mod source;
pub mod test_result;
pub mod time;

pub use cancel::CancelToken;
pub use inventory::Inventory;
pub use report::{Report, SCHEMA_VERSION};
pub use sample::{MetricId, Sample, SensorOrigin, Unit};
pub use source::{DataSource, Field, SourceKind, Sourced, field};
pub use test_result::{
    ParamValue, Severity, Statistics, TestEvent, TestKind, TestResult, TestStatus,
};
pub use time::UnixMillis;
