//! What every request handler of vault shares: its modules' stores, the key service and the
//! callers it knows.

use link::Link;
use protocol::RequestCheckers;
use sqlx::PgPool;

use crate::callers::{Callers, KnowCallersError, PostgresHasher, know_callers};
use crate::credentials::PostgresSealedStore;
use crate::keys::{Keys, OpenBaoMasterKey, PostgresKeyStore};

/// The service keys, the key service and `conductor`'s public request keys vault starts with.
pub struct Start<'a> {
    /// `OpenBao`, through the one client vault reaches it with.
    pub openbao: Link,
    pub openbao_token: &'a str,
    pub conductor_key: &'a str,
    pub egress_key: &'a str,
    pub requests: &'a RequestCheckers,
}

/// Vault could not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Callers(#[from] KnowCallersError),
}

#[derive(Clone)]
pub struct Vault {
    pub keys: Keys,
    pub sealed: PostgresSealedStore,
    pub hasher: PostgresHasher,
    pub callers: Callers,
    pub requests: RequestCheckers,
}

impl Vault {
    /// Hashes each caller's service key once, through the database, and reaches the key service
    /// only at its configured address.
    pub async fn start(pool: &PgPool, start: &Start<'_>) -> Result<Self, StartError> {
        let hasher = PostgresHasher::new(pool.clone());
        let callers = know_callers(&hasher, start.conductor_key, start.egress_key).await?;
        let master = OpenBaoMasterKey::new(start.openbao.clone(), start.openbao_token);
        Ok(Self {
            keys: Keys::new(PostgresKeyStore::new(pool.clone()), master),
            sealed: PostgresSealedStore::new(pool.clone()),
            hasher,
            callers,
            requests: start.requests.clone(),
        })
    }
}
