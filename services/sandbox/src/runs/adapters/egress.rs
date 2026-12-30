//! `egress`, the only way a run's call leaves.

use link::Link;

use super::super::domain::{Answer, Request};
use super::super::ports::{Egress, Unanswered};

const ANSWERED: u16 = 200;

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
