//! A fatal run error is independent of the operator's graceful loop stop.
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
pub struct RunFailure(Arc<Mutex<Vec<String>>>);

impl RunFailure {
    /// Keep the first cause, including errors raised by synchronous observers.
    pub fn fail(&self, message: impl Into<String>) {
        let mut errors = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if errors.is_empty() {
            errors.push(message.into());
        }
    }

    /// Preserve independent cleanup evidence without replacing the first cause.
    pub fn record_additional(&self, message: impl Into<String>) {
        let mut errors = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let message = message.into();
        if !errors.contains(&message) {
            errors.push(message);
        }
    }

    pub fn details(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn check(&self) -> Result<(), String> {
        match self.0.lock().unwrap_or_else(|e| e.into_inner()).first() {
            Some(message) => Err(message.clone()),
            None => Ok(()),
        }
    }
}
