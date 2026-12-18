//! Motor de telemetria.
//!
//! Etapa 1: trait de coletor e o worker genérico de polling, que roda em
//! thread própria e entrega amostras por canal, para que a UI nunca bloqueie
//! em leitura de sensor. Os coletores reais (`hwmon`, `/proc`...) e o ring
//! buffer chegam na Etapa 3.

use crossbeam_channel::{SendTimeoutError, Sender};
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

/// Fatia máxima de espera por espaço no canal antes de reconferir o
/// cancelamento. Limita a latência de `stop()` com o canal cheio.
const SEND_SLICE: Duration = Duration::from_millis(50);

/// Envia `event` esperando por espaço no canal em fatias de [`SEND_SLICE`],
/// reconferindo o cancelamento entre elas.
///
/// Com o canal cheio e o receptor vivo (UI lenta), o worker aplica
/// contrapressão em vez de descartar dados: nenhuma amostra ou erro se perde,
/// e o cancelamento continua sendo atendido em até `SEND_SLICE`. Um `send`
/// bloqueante comum ignoraria o cancelamento e travaria o `join`.
///
/// Retorna `false` se o worker deve encerrar (cancelado ou sem receptor).
fn send_cancellable(
    tx: &Sender<TelemetryEvent>,
    mut event: TelemetryEvent,
    cancel: &CancelToken,
) -> bool {
    loop {
        if cancel.is_cancelled() {
            return false;
        }
        match tx.send_timeout(event, SEND_SLICE) {
            Ok(()) => return true,
            Err(SendTimeoutError::Timeout(back)) => event = back,
            Err(SendTimeoutError::Disconnected(_)) => return false,
        }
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
                if !send_cancellable(&tx, event, &worker_cancel)
                    || worker_cancel.wait_timeout(interval)
                {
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

#[cfg(test)]
mod tests {
    use super::*;
    use model::{DataSource, MetricId, SensorOrigin, Unit, UnixMillis};
    use std::time::Instant;

    struct Fake {
        n: u32,
    }

    impl Collector for Fake {
        fn name(&self) -> &str {
            "fake"
        }

        fn poll(&mut self) -> Result<Vec<Sample>, TelemetryError> {
            self.n += 1;
            if self.n % 2 == 0 {
                return Err(TelemetryError::Unavailable("par".into()));
            }
            Ok(vec![Sample {
                metric: MetricId::new("fake"),
                value: f64::from(self.n),
                unit: Unit::Percent,
                timestamp: UnixMillis::now(),
                origin: SensorOrigin {
                    source: DataSource::mock(),
                    chip: None,
                    label: None,
                },
            }])
        }
    }

    #[test]
    fn worker_delivers_samples_and_errors_then_stops() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let handle = spawn_collector(Fake { n: 0 }, Duration::from_millis(1), tx).unwrap();
        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(first, TelemetryEvent::Samples(ref s) if s.len() == 1));
        let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(second, TelemetryEvent::Error { .. }));

        let start = Instant::now();
        handle.stop();
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn worker_exits_when_receiver_dropped() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        drop(rx);
        let handle = spawn_collector(Fake { n: 0 }, Duration::from_secs(60), tx).unwrap();
        // Sem receptor, a thread termina sozinha; stop() não deve travar.
        handle.stop();
    }

    /// Executa `f` em outra thread e falha se não terminar em `limit`, para
    /// que uma regressão de deadlock não pendure o CI.
    fn within<F: FnOnce() + Send + 'static>(limit: Duration, f: F) {
        let (done_tx, done_rx) = crossbeam_channel::bounded(1);
        thread::spawn(move || {
            f();
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(limit)
            .expect("operação não terminou no tempo limite");
    }

    #[test]
    fn stop_returns_with_full_bounded_channel() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let handle = spawn_collector(Fake { n: 0 }, Duration::from_millis(1), tx).unwrap();
        // Espera o canal encher; o receptor continua vivo e ninguém lê.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !rx.is_full() {
            assert!(Instant::now() < deadline, "canal não encheu");
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(20)); // worker bloqueado no envio
        within(Duration::from_secs(5), move || handle.stop());
        drop(rx);
    }
}
