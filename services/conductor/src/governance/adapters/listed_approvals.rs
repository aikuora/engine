//! The approvals of a list in conductor's PostgreSQL, each read and written as part of the work it belongs
//! to, which row-level security confines to its project.

use crate::database::{StoreError, Work};
use crate::ids::ApprovalId;

use super::super::domain::{Approval, ApprovalLifetime};
use super::approval_rows::{approval_columns, listed_of};
use super::postgres::unknown;

/// Puts the gathered `approvals` in one new list, in their order, answered within `lifetime` from now: its
/// id, or `None` when one of them was gathered no more.
pub(super) async fn list(
    work: &mut Work,
    approvals: &[&ApprovalId],
    lifetime: ApprovalLifetime,
) -> Result<Option<ApprovalId>, StoreError> {
    let ids: Vec<&str> = approvals.iter().map(|id| id.as_str()).collect();
    let listed: Vec<String> = sqlx::query_scalar(
        "WITH list AS (SELECT gen_random_uuid() AS id)
         UPDATE approval SET gathering = false, list_id = list.id, list_place = asked.place,
             expires_at = now() + make_interval(secs => $2)
         FROM list, unnest($1::uuid[]) WITH ORDINALITY AS asked(id, place)
         WHERE approval.id = asked.id AND approval.gathering AND approval.state = 'pending'
         RETURNING approval.list_id::text",
    )
    .bind(&ids)
    .bind(f64::from(lifetime.seconds()))
    .fetch_all(work.connection())
    .await?;
    match listed.first() {
        Some(list) if listed.len() == ids.len() => ApprovalId::parse(list)
            .map(Some)
            .map_err(|error| unknown(&error.0)),
        _ => Ok(None),
    }
}

/// The approvals of `list`, in the order they are shown, their rows held when `hold`.
pub(super) async fn of(
    work: &mut Work,
    list: &ApprovalId,
    hold: bool,
) -> Result<Vec<(ApprovalId, Approval)>, StoreError> {
    let query = if hold {
        approval_columns!("list_id = $1::uuid ORDER BY list_place FOR UPDATE")
    } else {
        approval_columns!("list_id = $1::uuid ORDER BY list_place")
    };
    let rows = sqlx::query(query)
        .bind(list.as_str())
        .fetch_all(work.connection())
        .await?;
    rows.iter().map(listed_of).collect()
}
