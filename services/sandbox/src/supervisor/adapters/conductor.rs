//! `conductor` as only `sandbox`'s main process asks it: which projects have work, and to record what
//! the walls around their processes refused.

use link::{Link, Outgoing};

use protocol::RefusedAttempts;

use super::super::ports::{AttemptRecord, PortError, WorkIndex};

const ANSWERED: u16 = 200;
const RECORDED: u16 = 204;

pub struct ConductorIndex {
    client: Link,
}

impl ConductorIndex {
    /// `conductor` through `client`.
    pub fn new(client: Link) -> Self {
        Self { client }
    }
}

impl WorkIndex for ConductorIndex {
    async fn projects_with_work(&self) -> Result<Vec<String>, PortError> {
        let ask = Outgoing {
            method: "GET",
            path: "/internal/v1/work/projects",
            bearer: None,
            body: None,
        };
        let answer = self
            .client
            .send(ask)
            .await
            .map_err(|error| PortError(error.to_string()))?;
        if answer.status != ANSWERED {
            return Err(PortError(format!("conductor answered {}", answer.status)));
        }
        let index: protocol::ProjectsWithWork = answer
            .json()
            .map_err(|error| PortError(error.to_string()))?;
        Ok(index.projects)
    }
}

pub struct ConductorRecord {
    client: Link,
}

impl ConductorRecord {
    /// `conductor` through `client`.
    pub fn new(client: Link) -> Self {
        Self { client }
    }
}

impl AttemptRecord for ConductorRecord {
    async fn record(&self, project: &str, refused: &RefusedAttempts) -> Result<(), PortError> {
        let path = format!("/internal/v1/projects/{project}/attempts");
        let answer = self
            .client
            .post_json(&path, refused)
            .await
            .map_err(|error| PortError(error.to_string()))?;
        if answer.status == RECORDED {
            Ok(())
        } else {
            Err(PortError(format!("conductor answered {}", answer.status)))
        }
    }
}
