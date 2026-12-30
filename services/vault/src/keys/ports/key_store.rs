//! Where project keys are kept.

use std::future::Future;

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::{ProjectKey, PublicKey, Wrapped};

pub trait KeyStore: Sync {
    /// The key of `project`, if it has one.
    fn key(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<ProjectKey>, StoreError>> + Send;

    /// Keeps `public` and `wrapped` as the key of `project` unless it has one; its key either
    /// way, so two first asks at once make one key.
    fn keep(
        &self,
        project: &ProjectId,
        public: &PublicKey,
        wrapped: &Wrapped,
    ) -> impl Future<Output = Result<ProjectKey, StoreError>> + Send;
}
