//! How a script waits for a tool whose run goes on.

use std::future::{Future, ready};

use super::super::super::super::domain::{Moment, SCRIPT_LIMITS};
use super::*;

/// Tools whose runs never end.
#[derive(Clone)]
struct Never;

impl ScriptCalls for Never {
    fn ask(
        &self,
        _: &str,
        _: &AskedTool,
    ) -> impl Future<Output = Result<ToolDecision, String>> + Send {
        ready(Ok(ToolDecision::Going))
    }
}

#[tokio::test(start_paused = true)]
async fn a_tool_that_never_ends_ends_the_script() {
    let mut host = self::host();
    let asked = host.call("get_order".to_owned(), "{}".to_owned()).await;
    assert!(asked.is_err());
    assert_eq!(host.stopped, Some(ScriptStop::Lost));
}

#[tokio::test(start_paused = true)]
async fn a_script_waiting_for_a_tool_asks_again_once_a_run_ends() {
    let host = self::host();
    let (signals, began) = (host.signals.clone(), tokio::time::Instant::now());
    let asked = AskedTool {
        sequence: 1,
        tool: "get_order".to_owned(),
        input: "{}".to_owned(),
    };
    let mut waiting = Box::pin(host.answered(&asked));
    tokio::select! {
        biased;
        _ = &mut waiting => panic!("it ended"),
        () = signals.queued() => {}
    }
    signals.end();
    tokio::select! {
        biased;
        _ = &mut waiting => panic!("it ended"),
        () = signals.queued() => {}
    }
    assert!(began.elapsed() < Duration::from_secs(1));
}

fn host() -> ScriptHost<Never> {
    ScriptHost {
        run_id: "run".to_owned(),
        calls: Never,
        signals: Signals::default(),
        system: System::at(Moment {
            unix_seconds: 0,
            seed: [0; 32],
        }),
        memory: Bounded::new(0),
        limits: SCRIPT_LIMITS,
        waited: Waited::default(),
        made: 0,
        printed: String::new(),
        printed_bytes: 0,
        refused: Vec::new(),
        stopped: None,
    }
}
