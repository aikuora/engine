//! What the walls around a project's process refused, reported through the work API as
//! `conductor serve` serves it, against conductor's own migrations in PostgreSQL 18.

use schema::{Operation, Served};
use serde_json::{Value, json};

use crate::callers::testing::{SANDBOX_KEY, project_key};
use crate::database::testing::{Database, PROJECT, database};
use crate::internal_api;
use crate::platform::without_vault;

const ATTEMPTS: Operation = Operation {
    contract: "internal/work.openapi.json",
    method: "POST",
    path: "/internal/v1/projects/{project_id}/attempts",
};

/// Reports `body` for `PROJECT` with the key `key`: the answer's status.
async fn reported(database: &Database, key: &str, body: &Value) -> u16 {
    Served::start(internal_api(without_vault(&database.app)))
        .await
        .unwrap()
        .with_key(key)
        .call(&ATTEMPTS, &[PROJECT], Some(body))
        .await
        .unwrap()
        .status
}

/// Every attempt recorded in `PROJECT`, naming no run: what was tried and its content, in order.
async fn recorded(database: &Database) -> Vec<(String, Value)> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT e.outcome, c.body FROM record_entry e JOIN record_content c ON c.id = e.content_id
         WHERE e.kind = 'attempt.refused' AND e.project_id = $1::uuid AND e.run_id IS NULL
         ORDER BY e.seq",
    )
    .bind(PROJECT)
    .fetch_all(&database.admin)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(tried, body)| (tried, serde_json::from_str(&body).unwrap()))
        .collect()
}

#[tokio::test]
async fn each_kind_of_attempt_is_an_entry_with_how_many_times_in_postgres() {
    let database = database().await;
    let body = json!({"attempts": [
        {"tried": "connection.tcp_ipv4", "count": 3},
        {"tried": "system_call.ptrace", "count": 1},
    ]});
    assert_eq!(reported(&database, SANDBOX_KEY, &body).await, 204);
    assert_eq!(
        recorded(&database).await,
        [
            ("connection.tcp_ipv4".to_owned(), json!({"count": 3})),
            ("system_call.ptrace".to_owned(), json!({"count": 1})),
        ]
    );
}

/// Code isolation attack 7: a project's process cannot forge an attempt, not even of its own
/// project.
#[tokio::test]
async fn a_project_s_own_key_records_no_attempt_in_postgres() {
    let database = database().await;
    let body = json!({"attempts": [{"tried": "connection.tcp_ipv4", "count": 1}]});
    assert_eq!(reported(&database, &project_key(PROJECT), &body).await, 403);
    assert_eq!(recorded(&database).await, []);
}
