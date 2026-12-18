//! Resultados de benchmarks e testes de estresse.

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

/// Estado de um teste. `Aborted` indica parada automática (watchdog, limite
/// térmico, falta de memória), diferente de `Cancelled` pelo usuário.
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

/// Valor de parâmetro de teste.
///
/// Serializado sem tag (`untagged`), o que traz limites conhecidos:
/// - inteiros acima de `i64::MAX` (ex.: `u64` grandes) não cabem em `Int` e
///   voltam do JSON como `Float`, com perda de precisão;
/// - um `Float` com valor inteiro escrito à mão sem casa decimal (`2`) é lido
///   como `Int`; o que este crate serializa (`2.0`) volta como `Float`;
/// - `NaN` e infinitos não existem em JSON (`serde_json` grava `null`, que
///   não volta como `ParamValue`). Quem cria parâmetros nas Etapas 4/5 deve
///   rejeitar valores não finitos antes de gravar o resultado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParamValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

/// Estatísticas agregadas de uma métrica medida durante o teste.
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

/// Evento registrado durante o teste (início de fase, throttling, erro de
/// verificação de memória, parada automática...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestEvent {
    pub timestamp: UnixMillis,
    pub severity: Severity,
    /// Código estável para filtros (ex.: `thermal_limit`).
    pub code: String,
    pub message: String,
}

/// Resultado de uma execução de benchmark ou estresse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestResult {
    /// Identificador estável do teste (ex.: `bench.memory.bandwidth`).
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
