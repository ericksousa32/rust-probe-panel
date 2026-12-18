//! Envelope versionado do relatório (snapshot exportável).

use crate::inventory::Inventory;
use crate::sample::Sample;
use crate::test_result::TestResult;
use crate::time::UnixMillis;
use serde::{Deserialize, Serialize};

/// Versão atual do schema do relatório. Incrementar a cada mudança
/// incompatível nos tipos serializados.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub schema_version: u32,
    pub generated_at: UnixMillis,
    /// Versão do rust-probe-panel que gerou o relatório.
    pub tool_version: String,
    #[serde(default)]
    pub inventory: Option<Inventory>,
    #[serde(default)]
    pub samples: Vec<Sample>,
    #[serde(default)]
    pub tests: Vec<TestResult>,
}

impl Report {
    /// Relatório vazio na versão de schema atual.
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
