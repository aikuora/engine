//! Runs of tool calls: what was asked, handing each out once, every call it asks for as a step of
//! the run, its attempts, waiting and replayed, and how each ended, a run whose step was rejected
//! or whose approval expired among them. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::platform_router;
pub use adapters::lost_runs_sweep::serve_lost;
#[cfg(test)]
pub use adapters::lost_runs_sweep::sweep_lost;
pub use adapters::postgres::PgRuns;
pub use adapters::rows::names_of;
pub use adapters::scripts::script_sha256_of;
pub use adapters::work::internal_router;
pub use application::{
    StepAnswer, allow_step, answer_runs, call_of, end_step, fail, failed_of, hold_person,
    mark_step, note_refused, person_in, person_of, request_session_script,
    request_session_tool_call, running_tool, session_run, session_runs, session_script_calls,
    step_of,
};
pub use domain::{
    CallFacts, ENGINE_CHANGED, NewScript, RUN_SCRIPT, Refusal, RunCall, RunState, ScriptCall, Sent,
    Step, StepState, TOGETHER, canonical, holds_nul, judge, storable_value,
};
pub use ports::{Pending, Sessions};
