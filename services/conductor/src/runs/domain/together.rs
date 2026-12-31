//! `together`, a tool a script calls with many inputs in one call. Each input is a run of its own, and
//! together they are a group: the script goes on once every run of it ended, whatever became of each,
//! unless one was rejected or expired, which ends the script.

use protocol::{SCRIPT_CALLS_MAX, SCRIPT_INPUT_MAX_BYTES};

use crate::governance::Gathered;
use crate::ids::AgentSessionId;

use super::{AskedTool, HeldScript, RunState, ToolRefusal};

/// What a script calls to use a tool with many inputs.
pub const TOGETHER: &str = "together";

/// A tool a script asks to call with many inputs: each as the call of its place, in order, the first
/// at `first`.
#[derive(Debug, Clone, PartialEq)]
pub struct AskedTogether<'a> {
    pub first: u32,
    pub calls: Vec<AskedTool<'a>>,
}

impl<'a> AskedTogether<'a> {
    /// The call of `tool` with `inputs`, the first at the place `first`; `None` when it has no input,
    /// or one past the last place a script has. An input over its limit is one that cannot run.
    pub fn read(first: u32, tool: &'a str, inputs: &'a [String]) -> Option<Self> {
        let count = u32::try_from(inputs.len())
            .ok()
            .filter(|count| *count > 0)?;
        let last = first.checked_add(count - 1)?;
        if last > SCRIPT_CALLS_MAX {
            return None;
        }
        let calls = (first..=last)
            .zip(inputs)
            .map(|(place, input)| {
                let small = input.len() <= SCRIPT_INPUT_MAX_BYTES;
                AskedTool::read(place, tool, if small { input } else { "" })
            })
            .collect();
        Some(Self { first, calls })
    }

    /// The place of the last input.
    pub fn last(&self) -> u32 {
        self.calls.last().map_or(self.first, |call| call.sequence)
    }
}

/// The runs a script started in groups, once one of them stopped running: where the script stands, the
/// session step that started it, if one did, whether a run of them still goes on, how the first the person
/// did not approve ended, if one did, and the writes that wait to be shown, in order. It is read from what
/// was saved alone, since a script that starts again has not asked for its calls again yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtRest {
    pub script: RunState,
    pub session: Option<(AgentSessionId, String)>,
    pub going: bool,
    pub unapproved: Option<RunState>,
    pub writes: Vec<Gathered>,
}

/// An input as it was kept: the run it started, with where it stands, its output, whether the person took
/// it out of its list, whether the engine refused a call of it, and whether one was sent whose answer is not known; or why it started none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptInput {
    Started {
        state: RunState,
        output: String,
        taken_out: bool,
        refused: bool,
        unknown: bool,
    },
    Refused(ToolRefusal),
}

/// What a script saved at the place of an input, and whether that is the same input of the same call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedInput {
    pub same: bool,
    pub kept: KeptInput,
}

/// A running script held for a `together`: the script, and what was saved at the place of each input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldTogether {
    pub script: HeldScript,
    pub saved: Vec<Option<SavedInput>>,
}

/// How the run of an input ended, as its script is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputOutcome {
    Done(String),
    /// It ended with no output to use: how, and why.
    Not(NotDone, String),
    /// It started no run.
    Refused(ToolRefusal),
}

/// How a run that gave no output to use ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotDone {
    TakenOut,
    Refused,
    Failed,
    Uncertain,
    Diverged,
}

impl NotDone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TakenOut => "taken_out",
            Self::Refused => "refused",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
            Self::Diverged => "diverged",
        }
    }
}

/// What a script is answered about a `together`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TogetherAnswer {
    /// A run of it goes on.
    Going,
    /// None goes on, and one waits for its approval or was not approved: the script's attempt ends.
    Wait,
    Returned(Vec<InputOutcome>),
    Diverged,
}

impl HeldTogether {
    /// What the call that starts at `first` is answered with what was saved, or `None` for one to be
    /// decided now. A call out of its place, or saved in part, is no replay of this script.
    pub fn answer(&self, first: u32) -> Option<TogetherAnswer> {
        if first == 0 || first > self.script.calls.saturating_add(1) {
            return Some(TogetherAnswer::Diverged);
        }
        if self.saved.iter().all(Option::is_none) {
            return None;
        }
        let same: Option<Vec<&KeptInput>> = self
            .saved
            .iter()
            .map(|saved| {
                saved
                    .as_ref()
                    .filter(|saved| saved.same)
                    .map(|saved| &saved.kept)
            })
            .collect();
        Some(same.map_or(TogetherAnswer::Diverged, |kept| at_rest(&kept)))
    }
}

/// How the call whose inputs are `kept` goes.
fn at_rest(kept: &[&KeptInput]) -> TogetherAnswer {
    let stands = |states: &[RunState]| {
        kept.iter()
            .any(|kept| matches!(kept, KeptInput::Started { state, taken_out: false, .. } if states.contains(state)))
    };
    if stands(&[RunState::Queued, RunState::Running]) {
        return TogetherAnswer::Going;
    }
    if stands(&[RunState::Waiting, RunState::Rejected, RunState::Expired]) {
        return TogetherAnswer::Wait;
    }
    TogetherAnswer::Returned(kept.iter().map(|kept| kept.outcome()).collect())
}

impl KeptInput {
    /// How the run, which ended, is told: by what the engine saved of its calls first, and only then
    /// by what its tool said.
    fn outcome(&self) -> InputOutcome {
        let (state, output, refused, unknown) = match self {
            Self::Refused(refusal) => return InputOutcome::Refused(*refusal),
            Self::Started {
                taken_out: true,
                output,
                ..
            } => return InputOutcome::Not(NotDone::TakenOut, output.clone()),
            Self::Started {
                state,
                output,
                refused,
                unknown,
                ..
            } => (*state, output.clone(), *refused, *unknown),
        };
        let not = match state {
            RunState::Succeeded => return InputOutcome::Done(output),
            // Run again, the tool asked for something else than the first time.
            RunState::Diverged => NotDone::Diverged,
            _ if unknown => NotDone::Uncertain,
            _ if refused => NotDone::Refused,
            _ => NotDone::Failed,
        };
        InputOutcome::Not(not, output)
    }
}

#[cfg(test)]
mod tests {
    use protocol::ScriptTool;

    use super::*;
    use crate::ids::PersonId;

    fn held(calls: u32, saved: Vec<Option<SavedInput>>) -> HeldTogether {
        let script = HeldScript {
            person: PersonId::parse("0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01").unwrap(),
            tools: Vec::<ScriptTool>::new(),
            calls,
            saved: None,
        };
        HeldTogether { script, saved }
    }

    fn started(state: RunState, (refused, unknown): (bool, bool)) -> SavedInput {
        let kept = KeptInput::Started {
            state,
            output: "out".to_owned(),
            taken_out: false,
            refused,
            unknown,
        };
        SavedInput { same: true, kept }
    }

    fn stands(states: &[RunState]) -> Option<TogetherAnswer> {
        let saved = states
            .iter()
            .map(|state| Some(started(*state, (false, false))));
        held(0, saved.collect()).answer(1)
    }

    #[test]
    fn it_goes_on_while_one_run_does_and_waits_only_once_none_does() {
        for (states, answer) in [
            ([RunState::Waiting, RunState::Queued], TogetherAnswer::Going),
            (
                [RunState::Running, RunState::Rejected],
                TogetherAnswer::Going,
            ),
            ([RunState::Waiting, RunState::Failed], TogetherAnswer::Wait),
            (
                [RunState::Succeeded, RunState::Rejected],
                TogetherAnswer::Wait,
            ),
            (
                [RunState::Expired, RunState::Succeeded],
                TogetherAnswer::Wait,
            ),
        ] {
            assert_eq!(stands(&states), Some(answer), "{states:?}");
        }
    }

    #[test]
    fn each_input_is_told_by_what_the_engine_saved_of_it() {
        let not = |not| InputOutcome::Not(not, "out".to_owned());
        let saved = vec![
            Some(started(RunState::Succeeded, (true, false))),
            Some(started(RunState::Failed, (false, false))),
            Some(started(RunState::Failed, (true, false))),
            Some(started(RunState::Failed, (true, true))),
            Some(started(RunState::Diverged, (false, true))),
            Some(SavedInput {
                same: true,
                kept: KeptInput::Refused(ToolRefusal::NoGrant),
            }),
        ];
        assert_eq!(
            held(0, saved).answer(1),
            Some(TogetherAnswer::Returned(vec![
                InputOutcome::Done("out".to_owned()),
                not(NotDone::Failed),
                not(NotDone::Refused),
                not(NotDone::Uncertain),
                not(NotDone::Diverged),
                InputOutcome::Refused(ToolRefusal::NoGrant),
            ]))
        );
    }

    /// One the person took out of its list ended, and is no answer to the rest.
    #[test]
    fn one_taken_out_is_told_so_and_stops_no_other() {
        let mut out = started(RunState::Rejected, (false, false));
        let KeptInput::Started { taken_out, .. } = &mut out.kept else {
            unreachable!()
        };
        *taken_out = true;
        let answered = |other| {
            let saved = vec![Some(out.clone()), Some(started(other, (false, false)))];
            held(0, saved).answer(1)
        };
        assert_eq!(
            answered(RunState::Succeeded),
            Some(TogetherAnswer::Returned(vec![
                InputOutcome::Not(NotDone::TakenOut, "out".to_owned()),
                InputOutcome::Done("out".to_owned()),
            ]))
        );
        assert_eq!(answered(RunState::Queued), Some(TogetherAnswer::Going));
        assert_eq!(answered(RunState::Rejected), Some(TogetherAnswer::Wait));
    }

    #[test]
    fn one_out_of_its_place_saved_in_part_or_that_differs_diverges() {
        let same = || Some(started(RunState::Succeeded, (false, false)));
        let mut other = same();
        other.as_mut().unwrap().same = false;
        let diverged = Some(TogetherAnswer::Diverged);
        assert_eq!(held(0, vec![same(), None]).answer(1), diverged);
        assert_eq!(held(0, vec![same(), other]).answer(1), diverged);
        assert_eq!(held(0, vec![None]).answer(0), diverged);
        assert_eq!(held(0, vec![None]).answer(2), diverged);
        assert_eq!(held(1, vec![None, None]).answer(2), None);
    }

    #[test]
    fn each_input_takes_a_place_up_to_the_last_a_script_has() {
        let inputs = vec!["{}".to_owned(), "x".repeat(SCRIPT_INPUT_MAX_BYTES + 1)];
        let asked = AskedTogether::read(3, "add_note", &inputs).unwrap();
        assert_eq!((asked.first, asked.last()), (3, 4));
        assert!(asked.calls[0].input.is_some());
        assert!(asked.calls[1].input.is_none());
        assert_eq!(AskedTogether::read(1, "add_note", &[]), None);
        assert_eq!(
            AskedTogether::read(SCRIPT_CALLS_MAX, "add_note", &inputs),
            None
        );
        assert_eq!(AskedTogether::read(u32::MAX, "add_note", &inputs), None);
    }
}
