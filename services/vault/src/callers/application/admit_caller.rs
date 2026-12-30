//! Admitting a request only from the caller its route answers.

use crate::database::StoreError;

use super::super::domain::{Caller, Callers};
use super::super::ports::Hasher;

/// Why a request is refused before vault does anything else.
#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error("no known service key")]
    Anonymous,
    #[error("this route answers another caller")]
    Other,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Admits a request whose service key is `presented` only when it is `expected`'s.
pub async fn admit_caller(
    hasher: &impl Hasher,
    callers: &Callers,
    presented: Option<&str>,
    expected: Caller,
) -> Result<(), Refusal> {
    let presented = presented.ok_or(Refusal::Anonymous)?;
    let caller = callers
        .identify(&hasher.hash(presented).await?)
        .ok_or(Refusal::Anonymous)?;
    if caller == expected {
        Ok(())
    } else {
        Err(Refusal::Other)
    }
}
