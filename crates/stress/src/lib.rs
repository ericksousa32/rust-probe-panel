//! Orquestrador de testes de estresse.
//!
//! Etapa 1: apenas interfaces. As cargas reais (CPU, RAM, GPU,
//! armazenamento), o watchdog e o orquestrador combinado chegam na Etapa 5.

use crossbeam_channel::Sender;
use model::{CancelToken, ParamValue, TestEvent, TestResult};
use std::collections::BTreeMap;
use std::time::Duration;

/// Erros do motor de estresse.
#[derive(Debug, thiserror::Error)]
pub enum StressError {
    #[error("parâmetro inválido {name}: {detail}")]
    InvalidParameter { name: String, detail: String },
    #[error("recurso indisponível: {0}")]
    ResourceUnavailable(String),
    #[error("limite de segurança atingido: {0}")]
    SafetyLimit(String),
    #[error("falha de E/S")]
    Io(#[from] std::io::Error),
}

/// Subsistema alvo da carga.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StressTarget {
    Cpu,
    Memory,
    Gpu,
    Storage,
}

/// Limites de parada automática aplicados pelo watchdog.
#[derive(Debug, Clone, PartialEq)]
pub struct SafetyLimits {
    pub max_duration: Duration,
    /// Temperatura que dispara parada automática, se definida.
    pub max_temperature_c: Option<f64>,
    /// Memória livre mínima a preservar (evita OOM killer na UI).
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

/// Configuração de uma execução de estresse.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StressConfig {
    pub limits: SafetyLimits,
    /// Parâmetros específicos da carga (threads, padrão de bits...).
    pub parameters: BTreeMap<String, ParamValue>,
}

/// Carga de estresse executável em thread própria.
///
/// A implementação deve verificar `cancel` com frequência, emitir eventos
/// relevantes por `events` e sempre devolver um [`TestResult`] coerente,
/// inclusive quando cancelada (`TestStatus::Cancelled`).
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
