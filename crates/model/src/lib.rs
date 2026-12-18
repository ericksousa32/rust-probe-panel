//! Modelo de dados compartilhado do rust-probe-panel.
//!
//! Este crate contém apenas tipos (`serde`) e primitivas sem dependências de
//! sistema. Ele fica na base do grafo de dependências para que os motores
//! (`core-info`, `telemetry`, `bench`, `stress`) produzam dados no mesmo formato
//! que o `report` exporta e a `ui` exibe, sem que um motor dependa de outro.

pub mod cancel;
pub mod inventory;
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
