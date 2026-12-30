//! How a script waits for a tool whose run goes on.

use std::future::{Future, ready};
use std::sync::Mutex;

use super::super::super::super::domain::{Moment, SCRIPT_LIMITS};
use super::super::turns::Turns;
use super::*;

/// Tools that are always answered the same, and what was asked last.
#[derive(Clone)]
struct Always {
    answer: Result<ToolDecision, NotAsked>,
    asked: Arc<Mutex<Option<AskedTool>>>,
}

impl ScriptCalls for Always {
    fn ask(
        &self,
        _: &str,
        asked: &AskedTool,
    ) -> impl Future<Output = Result<ToolDecision, NotAsked>> + Send {
        *self.asked.lock().unwrap() = Some(asked.clone());
        ready(self.answer.clone())
    }

    fn ask_together(
        &self,
        _: &str,
        asked: &AskedTogether,
    ) -> impl Future<Output = Result<ToolDecision, NotAsked>> + Send {
        let first = AskedTool {
            sequence: asked.sequence,
            tool: asked.tool.clone(),
            input: asked.inputs[0].clone(),
        };
        *self.asked.lock().unwrap() = Some(first);
        ready(self.answer.clone())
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
    let ask = || host.calls.ask("run", &asked);
    let mut waiting = Box::pin(host.answered(ask, TOOL_WAIT_MAX));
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

#[tokio::test(start_paused = true)]
async fn a_call_conductor_will_not_take_ends_the_script_at_once() {
    let mut host = answering(Err(NotAsked::Refused));
    let began = tokio::time::Instant::now();
    let asked = host.call("get_order".to_owned(), "{}".to_owned()).await;
    assert!(asked.is_err());
    assert_eq!(host.stopped, Some(ScriptStop::Lost));
    assert!(began.elapsed() < ASK_AGAIN);
}

#[tokio::test]
async fn a_name_longer_than_any_tool_s_is_cut_before_it_is_asked_for() {
    let mut host = answering(Ok(ToolDecision::Failed("no such tool".to_owned())));
    let asked = host.call("\u{1}".repeat(900_000), "{}".to_owned()).await;
    assert_eq!(asked.unwrap(), Err("no such tool".to_owned()));
    let sent = host.calls.asked.lock().unwrap().take().unwrap();
    assert_eq!(sent.tool, "\u{1}".repeat(TOOL_NAME_MAX_CHARS));
}

#[tokio::test]
async fn each_input_of_a_together_takes_a_call_and_none_past_the_last_is_asked_for() {
    let mut host = answering(Ok(ToolDecision::Returned("[]".to_owned())));
    let inputs = |count: usize| vec!["{}".to_owned(); count];
    let tool = || "tag_customer".to_owned();
    host.together(tool(), inputs(150)).await.unwrap().unwrap();
    assert_eq!(
        host.together(tool(), inputs(0)).await.unwrap().unwrap(),
        "[]"
    );
    assert_eq!(host.made, 150);
    host.together(tool(), inputs(50)).await.unwrap().unwrap();
    assert_eq!(
        host.calls.asked.lock().unwrap().take().unwrap().sequence,
        151
    );
    assert!(host.together(tool(), inputs(1)).await.is_err());
    assert_eq!(host.stopped, Some(ScriptStop::Calls));
    assert_eq!(*host.calls.asked.lock().unwrap(), None);
}

#[tokio::test]
async fn inputs_over_their_limit_together_are_refused_and_take_no_call() {
    let mut host = answering(Ok(ToolDecision::Returned("[]".to_owned())));
    let half = "x".repeat(TOGETHER_INPUTS_MAX_BYTES / 2 + 1);
    let asked = host.together("get_order".to_owned(), vec![half.clone(), half]);
    let refused = "get_order: its inputs together are over 512 KiB";
    assert_eq!(asked.await.unwrap(), Err(refused.to_owned()));
    assert_eq!(host.made, 0);
}

fn host() -> ScriptHost<Always> {
    answering(Ok(ToolDecision::Going))
}

fn answering(answer: Result<ToolDecision, NotAsked>) -> ScriptHost<Always> {
    ScriptHost {
        run_id: "run".to_owned(),
        calls: Always {
            answer,
            asked: Arc::default(),
        },
        signals: Signals::default(),
        system: System::at(Moment {
            unix_seconds: 0,
            seed: [0; 32],
        }),
        memory: Bounded::new(0),
        limits: SCRIPT_LIMITS,
        waited: Waited::default(),
        place: Turns::of(1).place(),
        made: 0,
        printed: String::new(),
        printed_bytes: 0,
        refused: Vec::new(),
        stopped: None,
    }
}
