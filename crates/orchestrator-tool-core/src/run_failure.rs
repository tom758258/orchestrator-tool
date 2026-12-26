//! A fatal run error is independent of the operator's graceful loop stop.
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStage {
    Execution,
    Stream,
    Cleanup,
    Shutdown,
}

#[derive(Clone, Debug)]
pub struct RunIssue {
    pub stage: RunStage,
    pub message: String,
}

impl RunIssue {
    pub(crate) fn new(stage: RunStage, message: impl Into<String>) -> Self {
        Self {
            stage,
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RunFailure(Arc<Mutex<FailureRecords>>);

#[derive(Debug, Default)]
struct FailureRecords {
    errors: Vec<RunIssue>,
    reported_count: usize,
}

impl RunFailure {
    /// Keep the first cause, including errors raised by synchronous observers.
    pub fn fail(&self, message: impl Into<String>) {
        let mut records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if records.errors.is_empty() {
            records
                .errors
                .push(RunIssue::new(RunStage::Execution, message));
        }
    }

    /// Preserve independent cleanup evidence without replacing the first cause.
    pub fn record_additional(&self, message: impl Into<String>) {
        self.record(RunStage::Execution, message);
    }

    pub(crate) fn record(&self, stage: RunStage, message: impl Into<String>) {
        let mut records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let message = message.into();
        if !records.errors.iter().any(|issue| issue.message == message) {
            records.errors.push(RunIssue::new(stage, message));
        }
    }

    /// A synchronous Background action can return the same failure that its
    /// dispatcher recorded. Attach the exact source name when that record
    /// exists so the failed step and Run report refer to the same evidence.
    pub(crate) fn background_step_error(
        &self,
        id: &str,
        error: String,
    ) -> (String, Option<String>) {
        let prefix = format!("{id}: ");
        let qualified = format!("{prefix}{error}");
        let details = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if details.errors.iter().any(|e| e.message == qualified) {
            (qualified.clone(), Some(qualified))
        } else if error.starts_with(&prefix) && details.errors.iter().any(|e| e.message == error) {
            // A Capture OFF / final-flush reply can already carry its
            // source-qualified evidence. Do not qualify or report it twice.
            (error.clone(), Some(error))
        } else {
            (error, None)
        }
    }

    pub fn details(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .errors
            .iter()
            .map(|e| e.message.clone())
            .collect()
    }

    /// Core's final result incorporates all evidence currently recorded,
    /// including records already shown by the failed step. Mark that exact
    /// boundary; later Desktop CSV flushes are independent occurrences.
    pub(crate) fn details_for_final_report(&self) -> Vec<RunIssue> {
        let mut records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        records.reported_count = records.errors.len();
        records.errors.clone()
    }

    /// Evidence not yet incorporated into the Core completion result. The
    /// caller can append these without guessing from the formatted message.
    pub fn unreported_details(&self) -> Vec<String> {
        let records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        records.errors[records.reported_count..]
            .iter()
            .map(|e| e.message.clone())
            .collect()
    }

    pub fn check(&self) -> Result<(), String> {
        match self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .errors
            .first()
        {
            Some(issue) => Err(issue.message.clone()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_step_context_matches_only_the_named_source_and_exact_failure() {
        let failure = RunFailure::default();
        failure.record_additional("bg-a: identical error");
        failure.record_additional("bg-b: identical error");
        failure.record_additional("bg-a: separate flush failure");
        assert_eq!(
            failure.background_step_error("bg-a", "identical error".into()),
            (
                "bg-a: identical error".into(),
                Some("bg-a: identical error".into())
            )
        );
        assert_eq!(
            failure.background_step_error("bg-b", "identical error".into()),
            (
                "bg-b: identical error".into(),
                Some("bg-b: identical error".into())
            )
        );
        assert_eq!(
            failure.background_step_error("bg-c", "identical error".into()),
            ("identical error".into(), None)
        );
        assert_eq!(
            failure.background_step_error("bg-a", "error".into()),
            ("error".into(), None)
        );
        assert_eq!(
            failure.background_step_error("bg-a", "bg-a: separate flush failure".into()),
            (
                "bg-a: separate flush failure".into(),
                Some("bg-a: separate flush failure".into())
            )
        );
        assert_eq!(
            failure.background_step_error("bg-b", "bg-a: separate flush failure".into()),
            ("bg-a: separate flush failure".into(), None)
        );
        assert_eq!(failure.unreported_details(), failure.details());
        assert_eq!(
            failure
                .details_for_final_report()
                .into_iter()
                .map(|e| e.message)
                .collect::<Vec<_>>(),
            failure.details()
        );
        assert!(failure.unreported_details().is_empty());
        failure.record_additional("fg: later final flush");
        assert_eq!(failure.unreported_details(), ["fg: later final flush"]);
        assert_eq!(failure.check(), Err("bg-a: identical error".into()));
        assert_eq!(
            failure.details(),
            [
                "bg-a: identical error",
                "bg-b: identical error",
                "bg-a: separate flush failure",
                "fg: later final flush"
            ]
        );
    }
}
