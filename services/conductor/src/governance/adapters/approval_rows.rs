//! An approval's row as conductor's PostgreSQL keeps it, read back as the domain's approval.

use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::database::StoreError;
use crate::ids::{ApprovalId, NotAnId, PersonId, RunId, StepId};

use super::super::domain::{AnsweredBy, Approval, ApprovalState};
use super::postgres::unknown;

/// A query of approvals, `$where` choosing which, with every column an approval is read with.
macro_rules! approval_columns {
    ($where:literal) => {
        concat!(
            "SELECT id::text AS id, run_id::text AS run_id, step_id::text AS step_id,
                    person_id::text AS person_id, state, expires_at <= now() AS past,
                    NOT gathering AND list_id IS NULL AS alone,
                    answered_by::text AS answered_by, tree_version, node
             FROM approval WHERE ",
            $where
        )
    };
}

pub(super) use approval_columns;

/// An id as kept, which a constraint makes well formed.
fn kept_id<T>(parsed: Result<T, NotAnId>) -> Result<T, StoreError> {
    parsed.map_err(|error| unknown(&error.0))
}

/// The approval `row` holds, with the columns `approval_columns` names.
pub(super) fn approval_of(row: &PgRow) -> Result<Approval, StoreError> {
    let state: String = row.try_get("state")?;
    let past: Option<bool> = row.try_get("past")?;
    let (run, step, person) = of_whom(row)?;
    Ok(Approval {
        run,
        step,
        person,
        state: ApprovalState::parse(&state).ok_or_else(|| unknown(&state))?,
        past: past.unwrap_or(false),
        alone: row.try_get("alone")?,
        answered: answered_by(row)?,
    })
}

/// The run and the step whose approval `row` holds, and the person who answers it.
fn of_whom(row: &PgRow) -> Result<(RunId, Option<StepId>, Option<PersonId>), StoreError> {
    let run: String = row.try_get("run_id")?;
    let step: Option<String> = row.try_get("step_id")?;
    let person: Option<String> = row.try_get("person_id")?;
    let person = person.map(|person| kept_id(PersonId::parse(&person)));
    Ok((
        kept_id(RunId::parse(&run))?,
        step.map(|step| kept_id(StepId::parse(&step))).transpose()?,
        person.transpose()?,
    ))
}

/// The approval of a list `row` holds, with its id.
pub(super) fn listed_of(row: &PgRow) -> Result<(ApprovalId, Approval), StoreError> {
    let id: String = row.try_get("id")?;
    Ok((kept_id(ApprovalId::parse(&id))?, approval_of(row)?))
}

/// Who answered an approval with which version and node, when it was answered.
fn answered_by(row: &PgRow) -> Result<Option<AnsweredBy>, StoreError> {
    let by: Option<String> = row.try_get("answered_by")?;
    let version: Option<i32> = row.try_get("tree_version")?;
    let node: Option<String> = row.try_get("node")?;
    let (Some(person), Some(version), Some(node)) = (by, version, node) else {
        return Ok(None);
    };
    Ok(Some(AnsweredBy {
        person: kept_id(PersonId::parse(&person))?,
        version: u32::try_from(version).map_err(|_| unknown(&version.to_string()))?,
        node,
    }))
}
