//! Stress test orchestrator.
//!
//! Stage 1: interfaces only. The real loads (CPU, RAM, GPU, storage), the
//! watchdog and the combined orchestrator arrive in stage 5.

use crossbeam_channel::Sender;
use model::{CancelToken, ParamValue, TestEvent, TestResult};
use std::collections::BTreeMap;
use std::time::Duration;

/// Stress engine errors.
#[derive(Debug, thiserror::Error)]
pub enum StressError {
    #[error("invalid parameter {name}: {detail}")]
    InvalidParameter { name: String, detail: String },
    #[error("resource unavailable: {0}")]
    ResourceUnavailable(String),
    #[error("safety limit reached: {0}")]
    SafetyLimit(String),
    #[error("I/O error")]
    Io(#[from] std::io::Error),
}

/// Subsystem targeted by the load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StressTarget {
    Cpu,
    Memory,
    Gpu,
    Storage,
}

/// Automatic stop limits enforced by the watchdog.
#[derive(Debug, Clone, PartialEq)]
pub struct SafetyLimits {
    pub max_duration: Duration,
    /// Temperature that triggers an automatic stop, if set.
    pub max_temperature_c: Option<f64>,
    /// Minimum free memory to preserve (keeps the OOM killer away from the UI).
    pub min_free_memory_bytes: u64,
}

impl Default for SafetyLimits {
    fn default() -> Self {
        Self {
            max_duration: Duration::from_secs(10 * 60),
            max_temperature_c: Some(95.0),
            min_free_memory_bytes: 1024 * 1024 * 1024,
        }
    }
}

/// Configuration of a stress run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StressConfig {
    pub limits: SafetyLimits,
    /// Load-specific parameters (threads, bit pattern...).
    pub parameters: BTreeMap<String, ParamValue>,
}

/// Stress load that runs on its own thread.
///
/// Implementations must check `cancel` often, emit relevant events through
/// `events` and always return a consistent [`TestResult`], including when
/// cancelled (`TestStatus::Cancelled`).
pub trait StressWorker: Send {
    fn id(&self) -> &str;
    fn target(&self) -> StressTarget;
    fn run(
        &mut self,
        config: &StressConfig,
        cancel: &CancelToken,
        events: &Sender<TestEvent>,
    ) -> Result<TestResult, StressError>;
}
