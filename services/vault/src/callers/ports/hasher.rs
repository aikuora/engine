//! A hash of a service key.

use std::future::Future;

use crate::database::StoreError;

use super::super::domain::KeyHash;

pub trait Hasher: Sync {
    /// The hash of `key`.
    fn hash(&self, key: &str) -> impl Future<Output = Result<KeyHash, StoreError>> + Send;
}
