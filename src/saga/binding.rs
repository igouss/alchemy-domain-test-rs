//! What only the JavaScript binding asks of sagas: where a run is, as the runtime holds its output.

use super::{SagaStatus, status_of};
use crate::dynamic::Val;
use crate::runtime::RunStatus;

impl SagaStatus<Val, Val> {
    pub(crate) fn held(run: Option<&RunStatus>) -> SagaStatus<Val, Val> {
        status_of(run, |ended| Ok(ended.clone()))
    }
}
