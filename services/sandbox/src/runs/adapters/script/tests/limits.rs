//! What stops a script: each limit, also when it catches every error.

use tokio::task::JoinSet;

use super::super::super::super::domain::{AskedTogether, AskedTool, SCRIPTS_AT_ONCE, ToolDecision};
use super::super::super::super::ports::NotAsked;
use super::*;

const LIMITS: &str = include_str!("../../../../../script/tests/limits.py");
/// The time of its own, in milliseconds, of a script that is to reach that limit, so no test waits
/// for the real one.
const SHORT_MILLIS: u64 = 1_000;
/// And that of one that is to reach another limit, which it does well before.
const LONG_MILLIS: u64 = 20_000;
/// How far past its time a script may go before it is cut: the longest step of Python that does not
/// look at the clock.
const LATE_MILLIS: u64 = 2_000;

#[tokio::test(flavor = "multi_thread")]
async fn each_limit_stops_a_script_that_catches_every_error() {
    let within = |time_millis| ScriptLimits {
        time_millis,
        ..SCRIPT_LIMITS
    };
    let (short, long) = (
        runtime(within(SHORT_MILLIS)).await,
        runtime(within(LONG_MILLIS)).await,
    );
    for script in written(LIMITS) {
        let (runtime, stop) = match script.gives.unwrap() {
            "time" => (&short, ScriptStop::Time),
            "memory" => (&long, ScriptStop::Memory),
            "output" => (&long, ScriptStop::Output),
            "calls" => (&long, ScriptStop::Calls),
            other => panic!("no limit is called {other}"),
        };
        let run = ran(runtime, script.text).await;
        assert_eq!(run.ended, ScriptEnded::Stopped(stop), "{}", script.name);
        let own_millis = run.own_micros / 1_000;
        assert!(
            own_millis < runtime.limits.time_millis + LATE_MILLIS,
            "{}",
            script.name
        );
    }
}

#[tokio::test]
async fn a_script_cannot_wait_on_the_clock_but_asyncio_goes_on() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let slept = ran(&runtime, "import time\ntime.sleep(3600)").await.ended;
    let message = "RuntimeError: a script cannot wait on the clock".to_owned();
    assert_eq!(
        slept,
        ScriptEnded::Failed {
            message,
            line: Some(2)
        }
    );
    let text = "import asyncio\nasyncio.run(asyncio.sleep(3600, 'done'))";
    assert_eq!(ran(&runtime, text).await.ended, returned("\"done\""));
}

/// Tools that take a second each: longer, all together, than a script's own time.
#[derive(Clone)]
struct Slow;

impl ScriptCalls for Slow {
    async fn ask(&self, _: &str, _: &AskedTool) -> Result<ToolDecision, NotAsked> {
        tokio::time::sleep(Duration::from_secs(1)).await;
        Ok(ToolDecision::Returned("1".to_owned()))
    }

    fn ask_together(
        &self,
        _: &str,
        _: &AskedTogether,
    ) -> impl Future<Output = Result<ToolDecision, NotAsked>> + Send {
        ready(Err(NotAsked::Refused))
    }
}

#[tokio::test]
async fn its_waits_for_tools_are_not_its_own_time() {
    let limits = ScriptLimits {
        time_millis: 1_500,
        ..SCRIPT_LIMITS
    };
    let runtime = runtime(limits).await;
    let script = script(&runtime, "sum(get_order(id=n) for n in range(3))");
    let run = runtime.run(&script, Slow, Signals::default()).await;
    let run = run.unwrap();
    assert_eq!(run.ended, returned("3"));
    assert!(run.own_micros < 1_500_000, "{}", run.own_micros);
}

#[tokio::test(flavor = "multi_thread")]
async fn scripts_at_their_limits_leave_the_one_beside_them_its_answer() {
    let limits = ScriptLimits {
        time_millis: 3_000,
        ..SCRIPT_LIMITS
    };
    let runtime = Arc::new(runtime(limits).await);
    let mut beside = JoinSet::new();
    for _ in 1..SCRIPTS_AT_ONCE {
        let runtime = Arc::clone(&runtime);
        beside.spawn(async move { ran(&runtime, "while True:\n    pass").await.ended });
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        ran(&runtime, "get_order('O0001')['id']").await.ended,
        returned("\"O0001\"")
    );
    assert_eq!(beside.len(), SCRIPTS_AT_ONCE - 1);
    while let Some(ended) = beside.join_next().await {
        assert_eq!(ended.unwrap(), ScriptEnded::Stopped(ScriptStop::Time));
    }
}

#[tokio::test]
async fn a_text_too_large_to_take_from_a_script_ends_it() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    for call in [
        "host.call('x' * 90_000_000, '{}')",
        "host.call('get_order', 'x' * 90_000_000)",
        "host.print('x' * 90_000_000)",
    ] {
        let text = format!("from wit.imports.aikuora.script_v0_1 import host\n{call}");
        let ended = ran(&runtime, &text).await.ended;
        let message = "the script stopped with an error".to_owned();
        let stopped = ScriptEnded::Failed {
            message,
            line: None,
        };
        assert_eq!(ended, stopped, "{call}");
    }
}
