//! An agent's script as a run: each tool it calls is saved at its place among the script's calls,
//! as a run the script started or as the refusal it got, and answered the same however often it is
//! asked, so a script that runs again from its start repeats nothing. A call that differs from the
//! one saved at its place, or an attempt that ends with fewer calls than were saved, ends it.

use std::borrow::Cow;

use protocol::{SCRIPT_CALLS_MAX, ScriptTool};
use serde_json::Value;

use crate::governance::ToolName;
use crate::ids::PersonId;

use super::{Outcome, RunState, holds_nul, storable};

/// The tool a script's run names, and an agent with scripts offers its model.
pub const RUN_SCRIPT: &str = "run_script";
/// The output of a script that ended because its component is not kept or no longer runs.
pub const ENGINE_CHANGED: &str = "engine_changed";
/// The output of a script whose attempt asked for fewer calls than an earlier one.
pub const FEWER_CALLS: &str = "the script, run again, called fewer tools than the first time";
/// The output of a run a script started that was queued or waited when the script ended.
pub const SCRIPT_ENDED: &str = "the script that called the tool ended before it ran";

/// A script before it is stored: its text and the tools its agent offers it.
pub struct NewScript<'a> {
    pub text: &'a str,
    pub tools: &'a [ScriptTool],
}

/// A script handed out: what `sandbox` runs, and whether its component is kept, so `sandbox` sends
/// it before the script waits only when it is not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandedScript {
    pub text: String,
    pub tools: Vec<ScriptTool>,
    pub unix_seconds: u64,
    pub seed: Vec<u8>,
    pub component_sha256: String,
    pub component_kept: bool,
}

/// A tool a script asks to call: its place among the script's calls, its name as it can be kept, and
/// its input, when it is a JSON object that can be kept.
#[derive(Debug, Clone, PartialEq)]
pub struct AskedTool<'a> {
    pub sequence: u32,
    pub tool: Cow<'a, str>,
    pub input: Option<Value>,
}

impl<'a> AskedTool<'a> {
    pub fn read(sequence: u32, tool: &'a str, input: &str) -> Self {
        let input = serde_json::from_str(input)
            .ok()
            .filter(|input: &Value| input.is_object() && !holds_nul(input));
        Self {
            sequence,
            // No tool's name has what this changes, so one that did is still not offered.
            tool: storable(tool),
            input,
        }
    }

    /// What identifies the call, so the same one asked again is known: its tool and its input.
    pub fn text(&self) -> String {
        let input = self.input.as_ref().map(Value::to_string);
        format!("{}\n{}", self.tool, input.unwrap_or_default())
    }
}

/// Why a tool a script asked to call was refused, so no run started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolRefusal {
    NotOffered,
    NoGrant,
    InvalidInput,
    TooManyCalls,
}

impl ToolRefusal {
    pub const ALL: [Self; 4] = [
        Self::NotOffered,
        Self::NoGrant,
        Self::InvalidInput,
        Self::TooManyCalls,
    ];

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|refusal| refusal.as_str() == text)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotOffered => "not_offered",
            Self::NoGrant => "no_grant",
            Self::InvalidInput => "invalid_input",
            Self::TooManyCalls => "too_many_calls",
        }
    }
}

/// A tool a script called, as its builder reads it: never its input or output. One that was refused
/// has no state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCall {
    pub tool: String,
    pub state: Option<RunState>,
    pub start: String,
    pub took_ms: Option<i64>,
}

/// What a script saved at the place of the call it asks for, and whether that is the same call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedCall {
    pub same: bool,
    pub kept: KeptCall,
}

/// A call as it was kept: the run it started, with where it stands and its output, or its refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptCall {
    Started(RunState, Option<String>),
    Refused(ToolRefusal),
}

/// A running script held for one of its calls: the person it acts for, the tools it was offered, how
/// many calls this attempt asked for, and what was saved at the call's place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldScript {
    pub person: PersonId,
    pub tools: Vec<ScriptTool>,
    pub calls: u32,
    pub saved: Option<SavedCall>,
}

/// What a script is answered about a tool it asked to call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolAnswer {
    /// The tool's run goes on.
    Going,
    /// The tool's run waits for its approval, or was not approved: the script's attempt ends.
    Wait,
    Returned(String),
    Failed(String),
    Refused(ToolRefusal),
    Diverged,
}

impl HeldScript {
    /// What the call `sequence` is answered with what was saved, or `None` for one to be decided
    /// now. A call out of its place is no replay of this script.
    pub fn answer(&self, sequence: u32) -> Option<ToolAnswer> {
        if sequence > SCRIPT_CALLS_MAX {
            return Some(ToolAnswer::Refused(ToolRefusal::TooManyCalls));
        }
        if sequence == 0 || sequence > self.calls.saturating_add(1) {
            return Some(ToolAnswer::Diverged);
        }
        let saved = self.saved.as_ref()?;
        Some(if saved.same {
            saved.kept.answer()
        } else {
            ToolAnswer::Diverged
        })
    }

    /// The tool `asked` names and the input it runs with, when the script was offered it and its
    /// input can run.
    pub fn offered<'a>(
        &self,
        asked: &'a AskedTool<'_>,
    ) -> Result<(ToolName, &'a Value), ToolRefusal> {
        let offered = self.tools.iter().any(|tool| tool.name == asked.tool);
        let tool = ToolName::parse(&asked.tool)
            .filter(|_| offered)
            .ok_or(ToolRefusal::NotOffered)?;
        let input = asked.input.as_ref().ok_or(ToolRefusal::InvalidInput)?;
        Ok((tool, input))
    }
}

impl KeptCall {
    fn answer(&self) -> ToolAnswer {
        let (state, output) = match self {
            Self::Refused(refusal) => return ToolAnswer::Refused(*refusal),
            Self::Started(state, output) => (state, output.clone().unwrap_or_default()),
        };
        match state {
            RunState::Queued | RunState::Running => ToolAnswer::Going,
            RunState::Waiting | RunState::Rejected | RunState::Expired => ToolAnswer::Wait,
            RunState::Succeeded => ToolAnswer::Returned(output),
            RunState::Failed | RunState::Diverged => ToolAnswer::Failed(output),
        }
    }
}

/// Where a script whose attempt ended waiting for the runs of one call, in these states, goes: it ends
/// as the first of them that was not approved; else it waits until every one ended, and then is queued
/// again.
pub fn script_after_wait(waited: &[RunState]) -> RunState {
    let unapproved = |state: &&RunState| state.unapproved().is_some();
    if let Some(ended) = waited.iter().find(unapproved) {
        return *ended;
    }
    if waited.iter().all(|state| state.ended()) {
        RunState::Queued
    } else {
        RunState::Waiting
    }
}

/// A script whose attempt ends: how many calls the attempt asked for, and how many were saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptAttempt {
    pub calls: u32,
    pub saved: u32,
}

impl ScriptAttempt {
    /// Whether an attempt that ended as `outcome` asked for fewer calls than an earlier one, so it is
    /// no replay of it. One whose component could not run asked for none, and says so itself.
    pub fn diverged(&self, outcome: Outcome) -> bool {
        outcome != Outcome::EngineChanged && self.calls < self.saved
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn held(calls: u32, saved: Option<SavedCall>) -> HeldScript {
        HeldScript {
            person: PersonId::parse("0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01").unwrap(),
            tools: vec![ScriptTool {
                name: "list_notes".to_owned(),
                fields: vec!["page".to_owned()],
                description: String::new(),
            }],
            calls,
            saved,
        }
    }

    fn started(state: RunState) -> SavedCall {
        SavedCall {
            same: true,
            kept: KeptCall::Started(state, Some("out".to_owned())),
        }
    }

    #[test]
    fn a_saved_call_is_answered_as_its_run_stands() {
        for (state, answer) in [
            (RunState::Queued, ToolAnswer::Going),
            (RunState::Running, ToolAnswer::Going),
            (RunState::Waiting, ToolAnswer::Wait),
            (RunState::Rejected, ToolAnswer::Wait),
            (RunState::Expired, ToolAnswer::Wait),
            (RunState::Succeeded, ToolAnswer::Returned("out".to_owned())),
            (RunState::Failed, ToolAnswer::Failed("out".to_owned())),
            (RunState::Diverged, ToolAnswer::Failed("out".to_owned())),
        ] {
            assert_eq!(held(0, Some(started(state))).answer(1), Some(answer));
        }
    }

    #[test]
    fn another_call_at_a_saved_place_or_one_out_of_place_diverges() {
        let mut other = started(RunState::Succeeded);
        other.same = false;
        assert_eq!(held(0, Some(other)).answer(1), Some(ToolAnswer::Diverged));
        assert_eq!(held(0, None).answer(0), Some(ToolAnswer::Diverged));
        assert_eq!(held(0, None).answer(2), Some(ToolAnswer::Diverged));
        assert_eq!(held(1, None).answer(2), None);
    }

    #[test]
    fn a_refused_call_is_refused_again_and_none_passes_the_most() {
        let saved = SavedCall {
            same: true,
            kept: KeptCall::Refused(ToolRefusal::NoGrant),
        };
        let refused = |refusal| Some(ToolAnswer::Refused(refusal));
        assert_eq!(
            held(0, Some(saved)).answer(1),
            refused(ToolRefusal::NoGrant)
        );
        let most = held(SCRIPT_CALLS_MAX, None);
        assert_eq!(
            most.answer(SCRIPT_CALLS_MAX + 1),
            refused(ToolRefusal::TooManyCalls)
        );
        for refusal in ToolRefusal::ALL {
            assert_eq!(ToolRefusal::parse(refusal.as_str()), Some(refusal));
        }
    }

    #[test]
    fn only_a_tool_offered_with_an_object_runs() {
        let script = held(0, None);
        let asked = |tool, input| AskedTool::read(1, tool, input);
        let fine = asked("list_notes", r#"{"page":1}"#);
        assert_eq!(script.offered(&fine).unwrap().1, &json!({"page": 1}));
        for (tool, input, refusal) in [
            ("run_script", "{}", ToolRefusal::NotOffered),
            ("no tool", "{}", ToolRefusal::NotOffered),
            ("list_notes", "[1]", ToolRefusal::InvalidInput),
            ("list_notes", "no json", ToolRefusal::InvalidInput),
            ("list_notes", r#"{"a":"\u0000"}"#, ToolRefusal::InvalidInput),
        ] {
            assert_eq!(script.offered(&asked(tool, input)), Err(refusal), "{tool}");
        }
    }

    #[test]
    fn a_script_waits_for_its_run_goes_on_after_it_and_ends_with_a_no() {
        for (waited, goes) in [
            (&[RunState::Waiting][..], RunState::Waiting),
            (&[RunState::Running], RunState::Waiting),
            (&[RunState::Rejected], RunState::Rejected),
            (&[RunState::Expired], RunState::Expired),
            (&[RunState::Succeeded], RunState::Queued),
            (&[RunState::Failed], RunState::Queued),
            (&[RunState::Succeeded, RunState::Queued], RunState::Waiting),
            (&[RunState::Running, RunState::Rejected], RunState::Rejected),
            (&[RunState::Failed, RunState::Diverged], RunState::Queued),
        ] {
            assert_eq!(script_after_wait(waited), goes, "{waited:?}");
        }
    }

    #[test]
    fn an_attempt_with_fewer_calls_diverged_unless_its_component_never_ran() {
        let attempt = |calls| ScriptAttempt { calls, saved: 2 };
        assert!(attempt(1).diverged(Outcome::Succeeded));
        assert!(!attempt(2).diverged(Outcome::Succeeded));
        assert!(!attempt(0).diverged(Outcome::EngineChanged));
    }
}
