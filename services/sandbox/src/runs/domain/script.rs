//! An agent's script: what a run of one runs with, its limits, what `conductor` answers each tool it
//! calls, and how its attempt ended, in the words its model reads.

use protocol::SCRIPT_CALLS_MAX;
use serde_json::json;

use super::{Finished, Outcome, RUN_MEMORY_MAX_BYTES};

/// The most a script gives back, what it returns and what it prints together, in bytes of JSON.
pub const SCRIPT_OUTPUT_MAX_BYTES: usize = 32 * 1024;
/// The longest message of a script's own error, in characters; the rest is cut.
const SCRIPT_MESSAGE_MAX_CHARS: usize = 2_000;
/// The time of its own a script may take, in milliseconds, its waits for tools left out.
pub const SCRIPT_TIME_LIMIT_MILLIS: u64 = 60_000;
/// How many scripts a project's process holds at once, beside its tools' runs: a script that waits
/// for a tool takes no place a tool needs, or enough of them would wait for ever.
pub const SCRIPTS_AT_ONCE: usize = 8;
/// The most names of refused capabilities an attempt reports.
pub const REFUSED_MAX: usize = 16;

/// How far a script may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    pub time_millis: u64,
    pub memory_bytes: usize,
    pub output_bytes: usize,
    pub calls: u32,
}

/// The limits of every script.
pub const SCRIPT_LIMITS: ScriptLimits = ScriptLimits {
    time_millis: SCRIPT_TIME_LIMIT_MILLIS,
    memory_bytes: RUN_MEMORY_MAX_BYTES,
    output_bytes: SCRIPT_OUTPUT_MAX_BYTES,
    calls: SCRIPT_CALLS_MAX,
};

/// What a script reads as its clock and draws its random numbers from, saved when it first ran, so
/// it repeats itself when it runs again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub unix_seconds: u64,
    pub seed: [u8; 32],
}

/// A tool a script may call: its name, its input's fields in order, and what it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptTool {
    pub name: String,
    pub fields: Vec<String>,
    pub description: String,
}

/// One script to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub run_id: String,
    pub text: String,
    pub tools: Vec<ScriptTool>,
    pub moment: Moment,
    /// The SHA-256 of the component it began with, the only one it may go on with.
    pub component_sha256: String,
    /// Whether `conductor` keeps that component, without which the script may not wait.
    pub component_kept: bool,
}

/// A tool a script asks to call: its place among the script's calls, its name, and its input as JSON
/// text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedTool {
    pub sequence: u32,
    pub tool: String,
    pub input: String,
}

/// A tool a script asks to call with many inputs at once: the place of the first among its calls, and
/// each input, which takes a place of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedTogether {
    pub sequence: u32,
    pub tool: String,
    pub inputs: Vec<String>,
}

/// What `conductor` answers a tool a script asks to call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolDecision {
    /// The tool's run goes on: ask again.
    Going,
    /// The tool's run waits for an approval, so the script's attempt ends here.
    Wait,
    /// The tool's run ended with this output.
    Returned(String),
    /// The tool's run failed, or the tool was refused, for this reason, which the script sees.
    Failed(String),
    /// The script, run again, asked for another tool or input than before, which ends it.
    Diverged,
}

/// Why a script's attempt stopped before its last line, where nothing it does can go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptStop {
    Waiting,
    Diverged,
    Time,
    Memory,
    Output,
    Calls,
    /// It asked the system for something no script gets, whose type has no way to say no.
    Refused,
    /// `conductor` could not say how a tool it called ended.
    Lost,
    /// The component it began with is not kept, or no longer runs in this engine.
    EngineChanged,
}

impl ScriptStop {
    /// What the model reads about it.
    fn told(self) -> &'static str {
        match self {
            Self::Waiting => "the script waits for an approval",
            Self::Diverged => {
                "the script, run again, asked for something else than the first time, so it diverged"
            }
            Self::Time => "the script ran past its 60 seconds",
            Self::Memory => "the script used more than its 256 MB of memory",
            Self::Output => {
                "the script returned and printed more than its 32 KiB: return only the result"
            }
            Self::Calls => "the script called more than its 200 tools",
            Self::Refused => {
                "the script asked for a file, a connection or another thing no script has"
            }
            Self::Lost => "it is not known how a tool the script called ended",
            Self::EngineChanged => {
                "the engine changed while the script waited, and it cannot go on in this one"
            }
        }
    }

    fn outcome(self) -> Outcome {
        match self {
            Self::Waiting => Outcome::Waiting,
            Self::Diverged => Outcome::Diverged,
            Self::EngineChanged => Outcome::EngineChanged,
            _ => Outcome::Failed,
        }
    }
}

/// How a script's attempt ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptEnded {
    /// Its last expression, as JSON text.
    Returned(String),
    /// Its error, and at which of its lines.
    Failed {
        message: String,
        line: Option<u32>,
    },
    Stopped(ScriptStop),
}

/// What running a script gave: how it ended, what it printed, what it asked the system for and did
/// not get, and its times.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRun {
    pub ended: ScriptEnded,
    pub printed: String,
    pub refused: Vec<String>,
    pub startup_micros: u64,
    /// Its own time, without its waits for tools.
    pub own_micros: u64,
}

impl Finished {
    /// The end of the script `run`: its output is a JSON object with its `value`, or its `error` and
    /// `line`, and what it `printed`.
    pub fn of_script(run: ScriptRun) -> Self {
        let printed = json!(run.printed);
        let (outcome, output) = match run.ended {
            // The value goes as the script wrote it, since reading it would round its numbers.
            ScriptEnded::Returned(value) => (
                Outcome::Succeeded,
                format!("{{\"value\":{value},\"printed\":{printed}}}"),
            ),
            ScriptEnded::Failed { message, line } => {
                let message: String = message.chars().take(SCRIPT_MESSAGE_MAX_CHARS).collect();
                let output = json!({"error": message, "line": line, "printed": printed});
                (Outcome::Failed, output.to_string())
            }
            ScriptEnded::Stopped(ScriptStop::Waiting) => (Outcome::Waiting, String::new()),
            ScriptEnded::Stopped(stop) => (
                stop.outcome(),
                json!({"error": stop.told(), "line": null, "printed": printed}).to_string(),
            ),
        };
        Self {
            outcome,
            output,
            startup_micros: run.startup_micros,
            run_micros: run.own_micros,
            refused: run.refused,
        }
    }

    /// A script that failed for `reason` before its first line.
    pub fn failed_script(reason: &str) -> Self {
        let output = json!({"error": reason, "line": null, "printed": ""});
        Self::failed(&output.to_string(), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ended: ScriptEnded) -> Finished {
        Finished::of_script(ScriptRun {
            ended,
            printed: "a \"b\"\n".to_owned(),
            refused: Vec::new(),
            startup_micros: 1,
            own_micros: 2,
        })
    }

    #[test]
    fn a_value_keeps_every_digit_the_script_wrote() {
        let ended = run(ScriptEnded::Returned(
            "123456789012345678901234567890".to_owned(),
        ));
        assert_eq!(ended.outcome, Outcome::Succeeded);
        assert_eq!(
            ended.output,
            r#"{"value":123456789012345678901234567890,"printed":"a \"b\"\n"}"#
        );
    }

    #[test]
    fn what_it_asked_the_system_for_is_reported_however_it_ends() {
        let refused = vec!["wasi:sockets/tcp".to_owned()];
        for ended in [
            ScriptEnded::Returned("1".to_owned()),
            ScriptEnded::Stopped(ScriptStop::Waiting),
            ScriptEnded::Stopped(ScriptStop::Time),
        ] {
            let ended = Finished::of_script(ScriptRun {
                ended,
                printed: String::new(),
                refused: refused.clone(),
                startup_micros: 1,
                own_micros: 2,
            });
            assert_eq!(ended.refused, refused);
        }
    }

    #[test]
    fn a_failure_says_its_line_and_what_was_printed_before_it() {
        let ended = run(ScriptEnded::Failed {
            message: "NameError: name 'x' is not defined".to_owned(),
            line: Some(3),
        });
        assert_eq!(ended.outcome, Outcome::Failed);
        let output: serde_json::Value = serde_json::from_str(&ended.output).unwrap();
        assert_eq!(output["line"], 3);
        assert_eq!(output["printed"], "a \"b\"\n");
    }

    #[test]
    fn each_stop_ends_the_attempt_its_own_way() {
        for (stop, outcome) in [
            (ScriptStop::Waiting, Outcome::Waiting),
            (ScriptStop::Diverged, Outcome::Diverged),
            (ScriptStop::Time, Outcome::Failed),
            (ScriptStop::Memory, Outcome::Failed),
            (ScriptStop::Output, Outcome::Failed),
            (ScriptStop::Calls, Outcome::Failed),
            (ScriptStop::Refused, Outcome::Failed),
            (ScriptStop::Lost, Outcome::Failed),
            (ScriptStop::EngineChanged, Outcome::EngineChanged),
        ] {
            assert_eq!(run(ScriptEnded::Stopped(stop)).outcome, outcome);
        }
    }

    #[test]
    fn the_longest_output_a_script_can_give_fits_in_a_result() {
        // JSON writes a control character as six.
        let ended = run(ScriptEnded::Failed {
            message: "\u{1}".repeat(SCRIPT_MESSAGE_MAX_CHARS + 1),
            line: Some(1),
        });
        let longest = ended.output.len() + SCRIPT_OUTPUT_MAX_BYTES;
        assert!(longest < super::super::OUTPUT_MAX_CHARS, "{longest}");
    }
}
