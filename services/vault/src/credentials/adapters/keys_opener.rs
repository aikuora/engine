//! The port of credentials to the keys module, through its public interface.

use crate::ids::ProjectId;
use crate::keys::{Keys, OpenSealedError, Sealing};

use super::super::domain::SealedCredential;
use super::super::ports::{OpenError, Opener};

impl Opener for Keys {
    async fn open(
        &self,
        project: &ProjectId,
        sealed: &SealedCredential,
        info: &[u8],
    ) -> Result<Vec<u8>, OpenError> {
        let sealing = Sealing {
            key: &sealed.key,
            enc: &sealed.enc,
            ciphertext: &sealed.ciphertext,
            info,
        };
        Keys::open(self, project, &sealing)
            .await
            .map_err(|error| match error {
                OpenSealedError::OtherKey | OpenSealedError::NotOpened => OpenError::NotOpened,
                other => OpenError::Failed(other.to_string()),
            })
    }
}
