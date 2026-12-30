//! What running work needs: where work comes from, where a version's component is read from, where
//! a tool and a script run, what decides each call they ask to make, and the way out.

use std::future::Future;
use std::sync::Arc;

use tokio::sync::Notify;
use tokio::sync::futures::Notified;

use super::domain::{
    Answer, Asked, AskedTogether, AskedTool, Decision, Finished, Handed, Request, Script,
    ScriptRun, ToolDecision, ToolRun, Work,
};

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// Why another unit gave a run nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unanswered {
    /// It was not reached, or could not answer now, so whether it did its part is not known: the run
    /// stops, unreported, and `conductor`, which knows, takes it back.
    Away,
    /// It said no, for this reason.
    Said(String),
}

/// `conductor`'s work API, for this sandbox's one project.
pub trait WorkSource: Send + Sync {
    /// The next run, handed out to this sandbox only; `None` when nothing is queued. A script is
    /// handed out only when `scripts` names, by its SHA-256, the component this sandbox runs new
    /// ones with.
    fn next(
        &self,
        scripts: Option<&str>,
    ) -> impl Future<Output = Result<Option<Handed>, PortError>> + Send;

    /// Tells `conductor` that this sandbox still has `runs`; one it does not name for a while is
    /// handed out again.
    fn hold(&self, runs: &[String]) -> impl Future<Output = Result<(), PortError>> + Send;

    fn report(
        &self,
        run_id: &str,
        finished: Finished,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// `conductor`'s call route, asked before each call a run makes.
pub trait CallRoute: Clone + Send + Sync + 'static {
    /// What `conductor` decided about the call `asked` of the run `run_id`; fails with why it
    /// could not be asked.
    fn ask(
        &self,
        run_id: &str,
        asked: &Asked,
    ) -> impl Future<Output = Result<Decision, Unanswered>> + Send;
}

/// Why `conductor` did not answer a tool a script asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAsked {
    /// It was not reached, or could not answer now: asking again may do.
    Unreached,
    /// It will not take the call, however often it is asked.
    Refused,
}

/// `conductor`'s route for the tools a script calls, each run there as a run of its own.
pub trait ScriptCalls: Clone + Send + Sync + 'static {
    /// What `conductor` answers the tool `asked` of the script `run_id`, however often it is asked;
    /// fails with why it did not.
    fn ask(
        &self,
        run_id: &str,
        asked: &AskedTool,
    ) -> impl Future<Output = Result<ToolDecision, NotAsked>> + Send;

    /// What `conductor` answers a tool asked for with many inputs at once: once the run of each ended,
    /// how each did, as a JSON list in the order of the inputs.
    fn ask_together(
        &self,
        run_id: &str,
        asked: &AskedTogether,
    ) -> impl Future<Output = Result<ToolDecision, NotAsked>> + Send;
}

/// What the runs of one process tell each other: that one ended, for the scripts that wait for a
/// tool, and that a script queued one, for the round that takes runs.
#[derive(Debug, Clone, Default)]
pub struct Signals(Arc<Told>);

#[derive(Debug, Default)]
struct Told {
    ended: Notify,
    queued: Notify,
}

impl Signals {
    /// Resolves once a run ends after this call.
    pub fn ended(&self) -> Notified<'_> {
        self.0.ended.notified()
    }

    pub fn end(&self) {
        self.0.ended.notify_waiters();
    }

    /// Resolves once a script queued a tool since this last resolved.
    pub fn queued(&self) -> Notified<'_> {
        self.0.queued.notified()
    }

    pub fn queue(&self) {
        self.0.queued.notify_one();
    }
}

/// `egress`, through which each call a run may make leaves.
pub trait Egress: Clone + Send + Sync + 'static {
    fn send(
        &self,
        request: &Request,
        body: String,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send;
}

/// The ways a run's calls go: asked of `conductor`, then sent through `egress`.
#[derive(Clone)]
pub struct Exits<C, E> {
    pub calls: C,
    pub egress: E,
}

/// `conductor`'s answer of an active version's component, which a run reads when no kept file of
/// it loads.
pub trait ComponentSource: Send + Sync {
    /// The bytes of the component the build of `version`, a checked id, kept.
    fn component(&self, version: &str) -> impl Future<Output = Result<Vec<u8>, Unanswered>> + Send;
}

/// The component a script began with, as `conductor` keeps it while the script waits, so it goes on
/// with it in another build of the engine.
pub trait ScriptComponents: Send + Sync {
    /// The bytes kept for the script `run_id`; `None` when none are.
    fn kept(&self, run_id: &str)
    -> impl Future<Output = Result<Option<Vec<u8>>, PortError>> + Send;

    /// Has `component` kept for the script `run_id`, which began with it.
    fn keep(
        &self,
        run_id: &str,
        component: Vec<u8>,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// Where a script runs: a fresh, isolated instance per attempt, within its limits, whose only way out
/// is the tools `conductor` runs for it.
pub trait ScriptRuntime: Send + Sync {
    /// The SHA-256 of the component new scripts run on.
    fn component_sha256(&self) -> &str;

    fn run<C: ScriptCalls>(
        &self,
        script: &Script,
        calls: C,
        signals: Signals,
    ) -> impl Future<Output = Result<ScriptRun, PortError>> + Send;
}

/// Where a tool runs: a fresh, isolated instance per run, within its limits, whose only way out is
/// the calls `conductor` lets it make.
pub trait ToolRuntime: Send + Sync {
    fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        exits: Exits<C, E>,
    ) -> impl Future<Output = Result<ToolRun, PortError>> + Send;
}
