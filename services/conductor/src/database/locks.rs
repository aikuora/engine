//! The locks a work holds until it ends, each on what a project names.

use crate::ids::{PersonId, ProjectId};

use super::{Hold, StoreError, Work};

/// The lock of one connector's calls, or one model provider's, in a project, held until the
/// transaction ends. Two whose names hash alike only wait on each other, which changes no outcome.
const CALLS_SHARED: &str =
    "SELECT pg_advisory_xact_lock_shared(hashtext($3), hashtext($1 || '/' || $2))";
const CALLS_ALONE: &str = "SELECT pg_advisory_xact_lock(hashtext($3), hashtext($1 || '/' || $2))";
/// Whose calls a lock holds: a connector's, or a model provider's, which may share its name; or
/// the tokens traded through an app, by its client id.
const CONNECTOR_CALLS: &str = "aikuora.calls";
const MODEL_CALLS: &str = "aikuora.model_calls";
const APP_TOKENS: &str = "aikuora.app_tokens";
/// A project's kept component of its unfinished scripts, by its SHA-256.
const SCRIPT_COMPONENTS: &str = "aikuora.script_components";
/// The refusals recorded for one person, counted against their cap.
const REFUSALS: &str = "aikuora.refusals";

impl Work {
    /// Holds `connector`'s calls in `project` until the work ends. A call is recorded only while
    /// its work holds them shared, and a revocation or an entry holds them alone, so each call is
    /// recorded wholly before or wholly after each of them, never across.
    pub async fn hold(
        &mut self,
        project: &ProjectId,
        connector: &str,
        hold: Hold,
    ) -> Result<(), StoreError> {
        self.lock((CONNECTOR_CALLS, project, connector), hold).await
    }

    /// Holds the calls of the declared model provider `name` in `project` until the work ends, as
    /// `hold` does a connector's: a model call is recorded only while its work holds them shared,
    /// and an entry or a revocation of the provider's key holds them alone.
    pub async fn hold_model(
        &mut self,
        project: &ProjectId,
        name: &str,
        hold: Hold,
    ) -> Result<(), StoreError> {
        self.lock((MODEL_CALLS, project, name), hold).await
    }

    /// Holds the tokens traded through the app `client_id` in `project`, at any of its issuers,
    /// until the work ends: an exchange or a token's check holds them shared, and removing the app
    /// alone, so each exchange and each check is judged wholly before or after a removal.
    pub async fn hold_app(
        &mut self,
        project: &ProjectId,
        client_id: &str,
        hold: Hold,
    ) -> Result<(), StoreError> {
        self.lock((APP_TOKENS, project, client_id), hold).await
    }

    /// Holds the component `sha256` of `project`'s scripts until the work ends: a script handed out
    /// holds it shared as it reads whether it is kept, and removing it alone.
    pub async fn hold_script_component(
        &mut self,
        project: &ProjectId,
        sha256: &str,
        hold: Hold,
    ) -> Result<(), StoreError> {
        self.lock((SCRIPT_COMPONENTS, project, sha256), hold).await
    }

    /// Holds `person`'s refusals in `project` alone until the work ends, so a refusal is counted
    /// against their cap and recorded in one step, however many come at once.
    pub async fn hold_refusals(
        &mut self,
        project: &ProjectId,
        person: &PersonId,
    ) -> Result<(), StoreError> {
        self.lock((REFUSALS, project, person.as_str()), Hold::Alone)
            .await
    }

    async fn lock(
        &mut self,
        (whose, project, name): (&str, &ProjectId, &str),
        hold: Hold,
    ) -> Result<(), StoreError> {
        let lock = match hold {
            Hold::Shared => CALLS_SHARED,
            Hold::Alone => CALLS_ALONE,
        };
        sqlx::query(lock)
            .bind(project.as_str())
            .bind(name)
            .bind(whose)
            .execute(&mut *self.transaction)
            .await?;
        Ok(())
    }
}
