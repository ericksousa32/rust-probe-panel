//! Benchmark suites.
//!
//! Stage 1: interfaces only. The real measurements and the statistics
//! computation arrive in stage 4.

use model::{CancelToken, ParamValue, TestResult};
use std::collections::BTreeMap;

/// Benchmark engine errors.
#[derive(Debug, thiserror::Error)]
pub enum BenchError {
    #[error("invalid parameter {name}: {detail}")]
    InvalidParameter { name: String, detail: String },
    #[error("environment too unstable to measure: {0}")]
    UnstableEnvironment(String),
    #[error("I/O error")]
    Io(#[from] std::io::Error),
}

/// Benchmark category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BenchCategory {
    Cpu,
    Memory,
    Storage,
}

/// Configuration of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchConfig {
    /// Iterations discarded as warm-up.
    pub warmup_iterations: u32,
    /// Measured iterations.
    pub iterations: u32,
    pub parameters: BTreeMap<String, ParamValue>,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            warmup_iterations: 3,
            iterations: 10,
            parameters: BTreeMap::new(),
        }
    }
}

/// Reproducible benchmark.
pub trait Benchmark: Send {
    fn id(&self) -> &str;
    fn category(&self) -> BenchCategory;
    fn run(&mut self, config: &BenchConfig, cancel: &CancelToken)
    -> Result<TestResult, BenchError>;
}
