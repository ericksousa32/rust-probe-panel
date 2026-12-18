//! Motor de telemetria.
//!
//! Etapa 1: trait de coletor e o worker genérico de polling, que roda em
//! thread própria e entrega amostras por canal, para que a UI nunca bloqueie
//! em leitura de sensor. Os coletores reais (`hwmon`, `/proc`...) e o ring
//! buffer chegam na Etapa 3.

use crossbeam_channel::Sender;
use model::{CancelToken, Sample};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Erros do motor de telemetria.
#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    #[error("falha de leitura do sensor {sensor}: {source}")]
    Read {
        sensor: String,
        #[source]
        source: std::io::Error,
    },
    #[error("valor inválido do sensor {sensor}: {detail}")]
    InvalidValue { sensor: String, detail: String },
    #[error("sensor indisponível: {0}")]
    Unavailable(String),
    #[error("falha ao iniciar a thread do coletor {collector}")]
    Spawn {
        collector: String,
        #[source]
        source: std::io::Error,
    },
}

/// Coletor de amostras de um grupo de sensores.
pub trait Collector: Send + 'static {
    /// Nome estável (usado no nome da thread e em logs).
    fn name(&self) -> &str;

    /// Lê os sensores uma vez. Deve ser rápido e não bloquear por muito tempo.
    fn poll(&mut self) -> Result<Vec<Sample>, TelemetryError>;
}

/// Mensagem enviada pelo worker de telemetria.
#[derive(Debug)]
pub enum TelemetryEvent {
    Samples(Vec<Sample>),
    /// Falha de leitura; o worker continua tentando no próximo ciclo.
    Error {
        collector: String,
        error: TelemetryError,
    },
}

/// Handle de um worker em execução. Cancela e aguarda a thread ao ser
/// descartado.
#[derive(Debug)]
pub struct WorkerHandle {
    cancel: CancelToken,
    thread: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Cancela e espera o término da thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() {
            // Pânico no coletor já foi isolado na thread; nada a propagar.
            let _ = thread.join();
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Inicia `collector` em thread dedicada, chamando `poll` a cada `interval`
/// até o cancelamento ou até o receptor do canal ser descartado.
pub fn spawn_collector<C: Collector>(
    mut collector: C,
    interval: Duration,
    tx: Sender<TelemetryEvent>,
) -> Result<WorkerHandle, TelemetryError> {
    let cancel = CancelToken::new();
    let worker_cancel = cancel.clone();
    let name = collector.name().to_owned();
    let thread = thread::Builder::new()
        .name(format!("telemetry-{name}"))
        .spawn(move || {
            while !worker_cancel.is_cancelled() {
                let event = match collector.poll() {
                    Ok(samples) => TelemetryEvent::Samples(samples),
                    Err(error) => TelemetryEvent::Error {
                        collector: collector.name().to_owned(),
                        error,
                    },
                };
                if tx.send(event).is_err() || worker_cancel.wait_timeout(interval) {
                    break;
                }
            }
        })
        .map_err(|source| TelemetryError::Spawn {
            collector: name,
            source,
        })?;
    Ok(WorkerHandle {
        cancel,
        thread: Some(thread),
    })
}
