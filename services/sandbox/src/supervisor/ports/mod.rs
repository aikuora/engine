//! What the supervisor needs: which projects have work, the processes it starts, and
//! where what their walls refuse is recorded.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use protocol::RefusedAttempts;

use crate::walls::Tally;

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// `conductor`'s answer on which projects have work.
pub trait WorkIndex: Send + Sync {
    fn projects_with_work(&self) -> impl Future<Output = Result<Vec<String>, PortError>> + Send;
}

/// The project's action record, which `conductor` keeps.
pub trait AttemptRecord: Send + Sync {
    /// Records what the walls around `project`'s process refused, whole or not at all.
    fn record(
        &self,
        project: &str,
        refused: &RefusedAttempts,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// The project processes this supervisor started.
pub trait Workers: Send {
    /// The projects whose process still runs; those that exited are forgotten.
    fn running(&mut self) -> BTreeSet<String>;

    /// Starts the process of `project`, handing it its project's key.
    fn start(&mut self, project: &str) -> impl Future<Output = Result<(), PortError>> + Send;

    /// What the walls refused since it was last asked, by project, given away.
    fn refused(&mut self) -> BTreeMap<String, Tally>;

    /// Takes back what was refused in `project` and could not be recorded, for the next time.
    fn keep(&mut self, project: String, refused: Tally);
}
