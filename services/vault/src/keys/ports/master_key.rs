//! The master key in a key service.

use std::future::Future;

use super::super::domain::{PrivateKey, Wrapped};

/// The key service did not wrap or unwrap.
#[derive(Debug, thiserror::Error)]
pub enum MasterKeyError {
    #[error("the key service cannot be reached: {0}")]
    Unavailable(String),
    #[error("the key service refused, answering {0}")]
    Refused(String),
}

/// The master key, which never leaves its key service; every use is the service's to log.
pub trait MasterKey: Sync {
    fn wrap(
        &self,
        private: &PrivateKey,
    ) -> impl Future<Output = Result<Wrapped, MasterKeyError>> + Send;

    fn unwrap(
        &self,
        wrapped: &Wrapped,
    ) -> impl Future<Output = Result<PrivateKey, MasterKeyError>> + Send;
}
