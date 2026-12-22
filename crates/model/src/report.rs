//! Versioned report envelope (exportable snapshot).

use crate::inventory::Inventory;
use crate::sample::Sample;
use crate::test_result::TestResult;
use crate::time::UnixMillis;
use serde::{Deserialize, Serialize};

/// Current report schema version. Bump on every incompatible change to the
/// serialized types.
///
/// - 1: stage 1.
/// - 2: fields may be `restricted`; new source kinds `file` and
///   `environment`. Version 1
///   reports still load.
pub const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub schema_version: u32,
    pub generated_at: UnixMillis,
    /// Version of rust-probe-panel that generated the report.
    pub tool_version: String,
    #[serde(default)]
    pub inventory: Option<Inventory>,
    #[serde(default)]
    pub samples: Vec<Sample>,
    #[serde(default)]
    pub tests: Vec<TestResult>,
}

impl Report {
    /// Empty report at the current schema version.
    pub fn new(tool_version: impl Into<String>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            generated_at: UnixMillis::now(),
            tool_version: tool_version.into(),
            inventory: None,
            samples: Vec::new(),
            tests: Vec::new(),
        }
    }
}
