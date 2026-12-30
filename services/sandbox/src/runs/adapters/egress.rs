//! `egress`, the only way a run's call leaves.

use link::Link;

use super::super::domain::{Answer, Request};
use super::super::ports::{Egress, Unanswered};

const ANSWERED: u16 = 200;
/// `egress` could not ask for the call to be recorded, so nothing was sent.
const AWAY: u16 = 503;

#[derive(Clone)]
pub struct EgressGate {
    client: Link,
}

impl EgressGate {
    /// `egress` through `client`.
    pub fn new(client: Link) -> Self {
        Self { client }
    }
}

impl Egress for EgressGate {
    async fn send(&self, request: &Request, body: String) -> Result<Answer, Unanswered> {
        let call = protocol::Call {
            request: request.clone(),
            body,
        };
        let answer = self
            .client
            .post_json("/v1/calls", &call)
            .await
            .map_err(|_| Unanswered::Away)?;
        if answer.status == AWAY {
            return Err(Unanswered::Away);
        }
        if answer.status != ANSWERED {
            let error: Result<protocol::Error, _> = answer.json();
            let said = error.map_or_else(|_| "egress refused the call".to_owned(), |e| e.error);
            return Err(Unanswered::Said(said));
        }
        let answer: protocol::Answer = answer
            .json()
            .map_err(|_| Unanswered::Said("egress answered something else".to_owned()))?;
        Ok(Answer {
            status: answer.status,
            body: answer.body,
        })
    }
}

#[cfg(test)]
mod tests {
    use axum::{Json, Router, http::StatusCode, routing::post};
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;

    /// How a call goes when `egress` answers `status`.
    async fn sent(status: StatusCode) -> Result<Answer, Unanswered> {
        let answer = (status, Json(json!({"error": "not recorded"})));
        let routes = Router::new().route("/v1/calls", post(|| async { answer }));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, routes).await });
        let gate = EgressGate::new(Link::new(&base).unwrap());
        gate.send(&"a.request".to_owned(), "{}".to_owned()).await
    }

    #[tokio::test]
    async fn a_call_that_could_not_be_recorded_loses_the_attempt_and_a_refused_one_is_told() {
        let away = sent(StatusCode::SERVICE_UNAVAILABLE).await;
        assert!(matches!(away, Err(Unanswered::Away)));
        let refused = sent(StatusCode::BAD_GATEWAY).await;
        assert!(matches!(refused, Err(Unanswered::Said(said)) if said == "not recorded"));
    }
}
