//! What a script's component imports beside its system: `aikuora:script/host`, whose calls are
//! numbered and asked of `conductor`, which runs each tool as a run of its own, and what it prints,
//! kept until the script ends. A tool whose run waits for its approval, or differs from the one
//! called before, traps, so the attempt ends there and the script goes no further.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use protocol::{SCRIPT_INPUT_MAX_BYTES, TOGETHER_INPUTS_MAX_BYTES};
use tokio::time::Instant;

use super::super::super::domain::{
    AskedTogether, AskedTool, REFUSED_MAX, ScriptLimits, ScriptStop, ToolDecision,
};
use super::super::super::ports::{NotAsked, ScriptCalls, Signals};
use super::super::limits::Bounded;
use super::system::{System, Systems};
use super::turns::Place;

wasmtime::component::bindgen!({
    path: "script/script.wit",
    world: "script",
    imports: { "aikuora:script/host.print": trappable, default: async | trappable },
    exports: { default: async },
});

pub use self::aikuora::script::host::{Host, add_to_linker};

/// How long a script waits for a run of its process to end before it asks again how its tool goes.
const ASK_AGAIN: Duration = Duration::from_secs(1);
/// The longest a script waits for one tool whose run goes on: many times what a run may take, so
/// only one that was lost reaches it.
const TOOL_WAIT_MAX: Duration = Duration::from_secs(300);
/// The most of a tool's name that is asked for: over any tool's, so a longer one, cut here, is still
/// no tool's and is refused and recorded as such.
const TOOL_NAME_MAX_CHARS: usize = 256;

/// The time a script spent waiting for tools, read by the clock that cuts it.
pub type Waited = Arc<AtomicU64>;

/// The state of one script's store.
pub struct ScriptHost<C> {
    pub run_id: String,
    pub calls: C,
    pub signals: Signals,
    pub system: System,
    pub memory: Bounded,
    pub limits: ScriptLimits,
    pub waited: Waited,
    /// Its turn to compute, left while it waits for a tool.
    pub place: Place,
    pub made: u32,
    pub printed: String,
    /// The bytes what it printed takes as JSON.
    pub printed_bytes: usize,
    pub refused: Vec<String>,
    pub stopped: Option<ScriptStop>,
}

impl<C: ScriptCalls> ScriptHost<C> {
    /// Ends the attempt for `stop`: the trap that ends it.
    fn stop(&mut self, stop: ScriptStop) -> wasmtime::Error {
        self.stopped = Some(stop);
        wasmtime::Error::msg("the script's attempt stopped")
    }

    /// How what `ask` asks `conductor` ended, asked until it did, for at most `most`.
    async fn answered<F>(&self, ask: impl Fn() -> F, most: Duration) -> ToolDecision
    where
        F: Future<Output = Result<ToolDecision, NotAsked>>,
    {
        let began = Instant::now();
        while began.elapsed() < most {
            let ended = self.signals.ended();
            match ask().await {
                Ok(ToolDecision::Going) => self.signals.queue(),
                // `conductor` could not be asked: asking again is safe, since it runs each once.
                Err(NotAsked::Unreached) => {}
                Err(NotAsked::Refused) => return ToolDecision::Going,
                Ok(decided) => return decided,
            }
            let _ended = tokio::time::timeout(ASK_AGAIN, ended).await;
        }
        ToolDecision::Going
    }

    /// What the script gets for the next `count` of its calls, asked of `conductor` with `ask`, or the
    /// trap that ends its attempt. Its turn to compute is another's meanwhile.
    async fn called<F>(
        &mut self,
        count: u32,
        ask: impl Fn() -> F,
    ) -> wasmtime::Result<Result<String, String>>
    where
        F: Future<Output = Result<ToolDecision, NotAsked>>,
    {
        self.made += count;
        let began = Instant::now();
        self.place.leave();
        let decided = self.answered(ask, TOOL_WAIT_MAX * count).await;
        let waited = u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.waited.fetch_add(waited, Ordering::Relaxed);
        self.place.take().await;
        match decided {
            ToolDecision::Returned(output) => Ok(Ok(output)),
            ToolDecision::Failed(reason) => Ok(Err(reason)),
            ToolDecision::Wait => Err(self.stop(ScriptStop::Waiting)),
            ToolDecision::Diverged => Err(self.stop(ScriptStop::Diverged)),
            ToolDecision::Going => Err(self.stop(ScriptStop::Lost)),
        }
    }
}

/// `tool` as far as it is asked for.
fn cut(tool: &str) -> String {
    tool.chars().take(TOOL_NAME_MAX_CHARS).collect()
}

impl<C: ScriptCalls> Host for ScriptHost<C> {
    async fn call(
        &mut self,
        tool: String,
        input: String,
    ) -> wasmtime::Result<Result<String, String>> {
        if self.made >= self.limits.calls {
            return Err(self.stop(ScriptStop::Calls));
        }
        let tool = cut(&tool);
        // Refused here, since `conductor` reads no body this large; it takes no number of a call.
        if input.len() > SCRIPT_INPUT_MAX_BYTES {
            return Ok(Err(format!("{tool}: its input is over 64 KiB")));
        }
        let asked = AskedTool {
            sequence: self.made + 1,
            tool,
            input,
        };
        let (calls, run_id) = (self.calls.clone(), self.run_id.clone());
        self.called(1, || calls.ask(&run_id, &asked)).await
    }

    async fn together(
        &mut self,
        tool: String,
        inputs: Vec<String>,
    ) -> wasmtime::Result<Result<String, String>> {
        let count = u32::try_from(inputs.len()).unwrap_or(u32::MAX);
        if count > self.limits.calls.saturating_sub(self.made) {
            return Err(self.stop(ScriptStop::Calls));
        }
        if count == 0 {
            return Ok(Ok("[]".to_owned()));
        }
        let tool = cut(&tool);
        // Refused here, since `conductor` reads no body this large; it takes no number of a call.
        if inputs.iter().map(String::len).sum::<usize>() > TOGETHER_INPUTS_MAX_BYTES {
            return Ok(Err(format!("{tool}: its inputs together are over 512 KiB")));
        }
        let asked = AskedTogether {
            sequence: self.made + 1,
            tool,
            inputs,
        };
        let (calls, run_id) = (self.calls.clone(), self.run_id.clone());
        self.called(count, || calls.ask_together(&run_id, &asked))
            .await
    }

    fn print(&mut self, text: String) -> wasmtime::Result<()> {
        // Text longer than the limit is not even written as JSON.
        if text.len() <= self.limits.output_bytes {
            self.printed_bytes += serde_json::json!(text).to_string().len() - 2;
            if self.printed_bytes <= self.limits.output_bytes {
                self.printed.push_str(&text);
                return Ok(());
            }
        }
        Err(self.stop(ScriptStop::Output))
    }
}

impl<C: ScriptCalls> Systems for ScriptHost<C> {
    fn system(&mut self) -> &mut System {
        &mut self.system
    }

    fn refuse(&mut self, function: &str) {
        if self.refused.len() < REFUSED_MAX && !self.refused.iter().any(|each| each == function) {
            self.refused.push(function.to_owned());
        }
    }

    fn end(&mut self) -> wasmtime::Error {
        self.stop(ScriptStop::Refused)
    }
}

#[cfg(test)]
mod tests;
