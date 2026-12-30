//! What a tool the model chose gives it back: the run's output, read as JSON when it is one, or
//! the tool's error, so a tool the turn does not offer, a call no Grant allows, an input that
//! cannot run, a failed run or an output over 64 KiB each reach the model as an error and nothing
//! else runs.

use protocol::{OUTPUT_TOO_LARGE, Returned, ToolError, ToolFailed, ToolResult};
use serde_json::{Value, json};

use crate::runs::{ENGINE_CHANGED, holds_nul, storable_value};

use super::events::{Event, Failure};

/// The most bytes of a tool's output that reach the model.
pub const RESULT_MAX_BYTES: usize = 64 * 1024;

const SUCCEEDED: &str = "succeeded";
const FAILED: &str = "failed";

/// What a chosen tool gave: its output, or its error.
#[derive(Debug, Clone, PartialEq)]
pub enum Ran {
    Returned(Value),
    Failed(ToolError),
}

fn failed(code: &str, parameters: Value) -> Ran {
    Ran::Failed(ToolError {
        code: code.to_owned(),
        parameters,
    })
}

/// `output` when it is JSON, as an event can keep it.
fn read(output: &str) -> Option<Value> {
    serde_json::from_str(output).ok().map(storable_value)
}

impl Ran {
    /// A tool the turn does not offer.
    pub fn not_offered(tool: &str) -> Self {
        failed("not_offered", json!({"tool": tool}))
    }

    /// A tool no Grant that applies lets run.
    pub fn no_grant(tool: &str) -> Self {
        failed("no_grant", json!({"tool": tool}))
    }

    /// A tool whose call the person who asked rejected, so nothing was sent.
    pub fn rejected(tool: &str) -> Self {
        failed("rejected", json!({"tool": tool}))
    }

    /// A tool whose call's approval expired before the person who asked answered it, so nothing
    /// was sent.
    pub fn expired(tool: &str) -> Self {
        failed("expired", json!({"tool": tool}))
    }

    /// An input that is not a JSON object, or holds a NUL character, which nothing keeps.
    pub fn invalid_input() -> Self {
        failed("invalid_input", json!({}))
    }

    /// A screen the person was shown.
    pub fn shown() -> Self {
        Self::Returned(json!({"shown": true}))
    }

    /// What a run that ended gives: its output, read as JSON when it is one, or, when it failed,
    /// the tool's error with that output; an output over 64 KiB, or one `sandbox` already found
    /// too large to report, reaches the model only as `output_too_large` and the limit.
    pub fn ended(succeeded: bool, output: Option<&str>) -> Self {
        let output = output.unwrap_or_default();
        if output.len() > RESULT_MAX_BYTES || (!succeeded && output == OUTPUT_TOO_LARGE) {
            return failed("output_too_large", json!({"limit": RESULT_MAX_BYTES}));
        }
        let value = read(output).unwrap_or_else(|| Value::String(output.to_owned()));
        if succeeded {
            Self::Returned(value)
        } else {
            failed("tool_failed", json!({"output": value}))
        }
    }

    /// What a script that ended gives: its value and what it printed, or its error, its line and
    /// what it printed before it, as the error's parameters.
    pub fn script_ended(succeeded: bool, output: Option<&str>) -> Self {
        let output = output.unwrap_or_default();
        if output == ENGINE_CHANGED {
            return failed(ENGINE_CHANGED, json!({}));
        }
        let value = read(output).unwrap_or_else(|| json!({"error": output}));
        if succeeded {
            Self::Returned(value)
        } else {
            failed("script_failed", value)
        }
    }

    /// What a script that asked, run again, for something else than before gives.
    pub fn diverged() -> Self {
        failed("diverged", json!({}))
    }

    /// The event that keeps it, for the script `tool_call_id`.
    pub fn script_event(&self, tool_call_id: &str) -> Event {
        let (state, output, error) = self.told();
        Event::ScriptEnded {
            tool_call_id: tool_call_id.to_owned(),
            state,
            output,
            error,
        }
    }

    /// Its state, its output and its error, as an event keeps them.
    fn told(&self) -> (String, Option<Value>, Option<Failure>) {
        match self {
            Self::Returned(output) => (SUCCEEDED.to_owned(), Some(output.clone()), None),
            Self::Failed(error) => (FAILED.to_owned(), None, Some(error.into())),
        }
    }

    /// The event that keeps it, for the tool call `tool_call_id`.
    pub fn event(&self, tool_call_id: &str) -> Event {
        let (state, output, error) = self.told();
        Event::ToolResult {
            tool_call_id: tool_call_id.to_owned(),
            state,
            output,
            error,
        }
    }

    /// What a kept tool result, a script's end or a screen says, if `event` is one.
    pub fn of_event(event: &Event) -> Option<(&str, Self)> {
        match event {
            Event::Answer {
                tree: Some(tree), ..
            } => return Some((&tree.tool_call_id, Self::shown())),
            Event::TreeRefused {
                tool_call_id,
                error,
            } => return Some((tool_call_id, Self::Failed(error.into()))),
            _ => {}
        }
        let (Event::ToolResult {
            tool_call_id,
            output,
            error,
            ..
        }
        | Event::ScriptEnded {
            tool_call_id,
            output,
            error,
            ..
        }) = event
        else {
            return None;
        };
        let ran = match (output, error) {
            (_, Some(error)) => Self::Failed(error.into()),
            (output, None) => Self::Returned(output.clone().unwrap_or(Value::Null)),
        };
        Some((tool_call_id, ran))
    }

    /// What the model reads of it, as the result of its choice `choice`.
    pub fn result(&self, choice: &str) -> ToolResult {
        match self {
            Self::Returned(output) => ToolResult::Returned(Returned {
                choice: choice.to_owned(),
                output: output.clone(),
            }),
            Self::Failed(error) => ToolResult::Failed(ToolFailed {
                choice: choice.to_owned(),
                error: error.clone(),
            }),
        }
    }
}

/// Whether the model's input for a tool may be stored and run: a JSON object without NUL.
pub fn runnable(input: &Value) -> bool {
    input.is_object() && !holds_nul(input)
}

#[cfg(test)]
mod tests {
    use crate::trees::Refused;

    use super::*;

    #[test]
    fn an_output_reaches_the_model_whole_up_to_64_kib() {
        let at_limit = format!("\"{}\"", "a".repeat(RESULT_MAX_BYTES - 2));
        assert!(matches!(
            Ran::ended(true, Some(&at_limit)),
            Ran::Returned(_)
        ));
        let over = "a".repeat(RESULT_MAX_BYTES + 1);
        let Ran::Failed(error) = Ran::ended(true, Some(&over)) else {
            panic!("an output over the limit reached the model");
        };
        assert_eq!(error.code, "output_too_large");
        assert_eq!(error.parameters["limit"], RESULT_MAX_BYTES);
    }

    #[test]
    fn a_run_sandbox_found_too_large_to_report_reaches_the_model_as_output_too_large() {
        let Ran::Failed(error) = Ran::ended(false, Some(OUTPUT_TOO_LARGE)) else {
            panic!("a run too large to report reached the model as its output");
        };
        assert_eq!(error.code, "output_too_large");
        assert_eq!(error.parameters["limit"], RESULT_MAX_BYTES);
    }

    #[test]
    fn an_output_is_read_as_json_when_it_is_one_and_a_failure_is_the_tool_s_error() {
        assert_eq!(
            Ran::ended(true, Some("{\"id\":1}")),
            Ran::Returned(json!({"id": 1}))
        );
        assert_eq!(
            Ran::ended(true, Some("plain")),
            Ran::Returned(json!("plain"))
        );
        assert_eq!(
            Ran::ended(false, Some("no_grant")),
            failed("tool_failed", json!({"output": "no_grant"}))
        );
    }

    #[test]
    fn an_output_with_an_escaped_nul_is_one_an_event_can_keep() {
        let kept = json!({"value": "a\u{FFFD}", "printed": ""});
        let output = r#"{"value":"a\u0000","printed":""}"#;
        assert_eq!(
            Ran::script_ended(true, Some(output)),
            Ran::Returned(kept.clone())
        );
        assert_eq!(Ran::ended(true, Some(output)), Ran::Returned(kept));
        assert_eq!(
            Ran::ended(true, Some(r#"{"\u0000":[1]}"#)),
            Ran::Returned(json!({"\u{FFFD}": [1]}))
        );
    }

    #[test]
    fn a_number_reaches_the_model_as_it_was_written() {
        for digits in [
            "18446744073709551615",
            "-9223372036854775808",
            "0.30000000000000004",
        ] {
            let Ran::Returned(value) = Ran::script_ended(true, Some(digits)) else {
                panic!("{digits} was read as an error");
            };
            assert_eq!(value.to_string(), digits);
        }
    }

    #[test]
    fn a_result_is_kept_and_read_back_as_the_model_reads_it() {
        let ran = Ran::not_offered("approve");
        let event = ran.event("t1/a1/c1");
        assert_eq!(Ran::of_event(&event), Some(("t1/a1/c1", ran.clone())));
        assert_eq!(
            serde_json::to_value(ran.result("toolu_01")).unwrap(),
            json!({"choice": "toolu_01", "error": {"code": "not_offered", "parameters": {"tool": "approve"}}})
        );
    }

    #[test]
    fn a_screen_refused_tells_the_model_where_and_why() {
        let refused = Refused::new("content[0]", "it lacks `label`");
        let event = Event::tree_refused("t1/a1/c1".to_owned(), &refused);
        let told = json!({"at": "content[0]", "why": "it lacks `label`"});
        assert_eq!(
            Ran::of_event(&event),
            Some(("t1/a1/c1", failed("tree_refused", told)))
        );
    }

    #[test]
    fn a_script_gives_its_value_its_own_error_or_that_the_engine_changed() {
        let output = r#"{"value":3,"printed":""}"#;
        assert_eq!(
            Ran::script_ended(true, Some(output)),
            Ran::Returned(json!({"value": 3, "printed": ""}))
        );
        let error = r#"{"error":"NameError: x","line":2,"printed":"a"}"#;
        assert_eq!(
            Ran::script_ended(false, Some(error)),
            failed(
                "script_failed",
                json!({"error": "NameError: x", "line": 2, "printed": "a"})
            )
        );
        assert_eq!(
            Ran::script_ended(false, Some(ENGINE_CHANGED)),
            failed("engine_changed", json!({}))
        );
        let ended = Ran::diverged();
        assert_eq!(
            Ran::of_event(&ended.script_event("t1/a1/c1")),
            Some(("t1/a1/c1", ended.clone()))
        );
    }

    #[test]
    fn only_an_object_without_nul_runs() {
        assert!(runnable(&json!({"text": "hello"})));
        assert!(!runnable(&json!("hello")));
        assert!(!runnable(&json!({"text": "a\u{0}b"})));
    }
}
