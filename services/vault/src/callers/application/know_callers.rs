//! Knowing the callers at start.

use crate::database::StoreError;

use super::super::domain::Callers;
use super::super::ports::Hasher;

/// The callers could not be known at start.
#[derive(Debug, thiserror::Error)]
pub enum KnowCallersError {
    #[error("conductor and egress must have different service keys")]
    SameKey,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The callers by the hashes of their keys, hashed once.
pub async fn know_callers(
    hasher: &impl Hasher,
    conductor_key: &str,
    egress_key: &str,
) -> Result<Callers, KnowCallersError> {
    let conductor = hasher.hash(conductor_key).await?;
    let egress = hasher.hash(egress_key).await?;
    Callers::new(conductor, egress).ok_or(KnowCallersError::SameKey)
}
