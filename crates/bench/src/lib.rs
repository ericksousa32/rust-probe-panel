//! Suítes de benchmark.
//!
//! Etapa 1: apenas interfaces. As medições reais e o cálculo de
//! estatísticas chegam na Etapa 4.

use model::{CancelToken, ParamValue, TestResult};
use std::collections::BTreeMap;

/// Erros do motor de benchmark.
#[derive(Debug, thiserror::Error)]
pub enum BenchError {
    #[error("parâmetro inválido {name}: {detail}")]
    InvalidParameter { name: String, detail: String },
    #[error("ambiente instável para medição: {0}")]
    UnstableEnvironment(String),
    #[error("falha de E/S")]
    Io(#[from] std::io::Error),
}

/// Categoria do benchmark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BenchCategory {
    Cpu,
    Memory,
    Storage,
}

/// Configuração de uma execução.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchConfig {
    /// Iterações descartadas para aquecimento.
    pub warmup_iterations: u32,
    /// Iterações medidas.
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

/// Benchmark reprodutível.
pub trait Benchmark: Send {
    fn id(&self) -> &str;
    fn category(&self) -> BenchCategory;
    fn run(&mut self, config: &BenchConfig, cancel: &CancelToken)
    -> Result<TestResult, BenchError>;
}
