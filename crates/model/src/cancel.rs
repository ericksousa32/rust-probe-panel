//! Cancelamento cooperativo compartilhado pelos workers dos motores.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Sinal de cancelamento clonável entre threads.
///
/// Workers devem consultar [`CancelToken::is_cancelled`] entre unidades de
/// trabalho e usar [`CancelToken::wait_timeout`] em vez de `thread::sleep`,
/// para que o cancelamento acorde a thread imediatamente.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sinaliza o cancelamento e acorda todas as threads em espera.
    pub fn cancel(&self) {
        let (lock, cvar) = &*self.inner;
        *lock.lock().unwrap_or_else(PoisonError::into_inner) = true;
        cvar.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        *self.inner.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Espera até `timeout` ou até o cancelamento. Retorna `true` se cancelado.
    pub fn wait_timeout(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.inner;
        let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let (guard, _) = cvar
            .wait_timeout_while(guard, timeout, |cancelled| !*cancelled)
            .unwrap_or_else(PoisonError::into_inner);
        *guard
    }
}
