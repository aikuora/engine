//! What other modules use of keys: its use cases, joined to their adapters.

use crate::ids::ProjectId;

use super::adapters::{HpkeCipher, OpenBaoMasterKey, PostgresKeyStore};
use super::application::{GetProjectKeyError, OpenSealedError, get_project_key, open_sealed};
use super::domain::{ProjectKey, Sealing};

/// Every project's keys: where they are kept, the master key that wraps them, and HPKE.
#[derive(Clone)]
pub struct Keys {
    store: PostgresKeyStore,
    master: OpenBaoMasterKey,
}

impl Keys {
    pub fn new(store: PostgresKeyStore, master: OpenBaoMasterKey) -> Self {
        Self { store, master }
    }

    /// The key of `project`, made on its first ask.
    pub async fn project_key(&self, project: &ProjectId) -> Result<ProjectKey, GetProjectKeyError> {
        get_project_key(&self.store, &self.master, &HpkeCipher, project).await
    }

    /// What `sealing` holds, when it is sealed for the current key of `project`.
    pub async fn open(
        &self,
        project: &ProjectId,
        sealing: &Sealing<'_>,
    ) -> Result<Vec<u8>, OpenSealedError> {
        open_sealed(&self.store, &self.master, &HpkeCipher, project, sealing).await
    }
}
