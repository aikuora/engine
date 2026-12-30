use std::collections::VecDeque;
use std::future::{Future, ready};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Barrier, Semaphore};

use super::super::domain::testing::signed;
use super::super::domain::{
    Answer, Asked, AskedTogether, AskedTool, Decision, Ended, Moment, Outcome, RUN_LIMITS, Request,
    ScriptEnded, ScriptRun, Stop, ToolDecision, ToolRun, Tools, Work,
};
use super::super::ports::Unanswered;
use super::*;

/// The longest any test waits for runs to end; only a run that never ends reaches it.
const BOUND: Duration = Duration::from_secs(10);

/// `conductor`'s queue of runs, which counts each time it is asked, and what was reported.
#[derive(Clone, Default)]
struct FakeWork {
    queued: Arc<Mutex<VecDeque<Handed>>>,
    asked: Arc<AtomicUsize>,
    reported: Arc<Mutex<Vec<(String, Finished)>>>,
    /// The runs said to be in flight, each time they were said.
    held: Arc<Mutex<Vec<Vec<String>>>>,
}

impl FakeWork {
    fn queue(runs: usize) -> Self {
        let work = Self::default();
        for run in 0..runs {
            work.add(Handed::Tool(self::work(&format!("run-{run}"))));
        }
        work
    }

    fn add(&self, handed: Handed) {
        self.queued.lock().unwrap().push_back(handed);
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn reported(&self) -> Vec<(String, Finished)> {
        self.reported.lock().unwrap().clone()
    }
}

impl WorkSource for FakeWork {
    fn next(
        &self,
        scripts: Option<&str>,
    ) -> impl Future<Output = Result<Option<Handed>, PortError>> + Send {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let mut queued = self.queued.lock().unwrap();
        let given = |handed: &Handed| scripts.is_some() || matches!(handed, Handed::Tool(_));
        let at = queued.iter().position(given);
        ready(Ok(at.and_then(|at| queued.remove(at))))
    }

    fn hold(&self, runs: &[String]) -> impl Future<Output = Result<(), PortError>> + Send {
        self.held.lock().unwrap().push(runs.to_vec());
        ready(Ok(()))
    }

    fn report(
        &self,
        run_id: &str,
        finished: Finished,
    ) -> impl Future<Output = Result<(), PortError>> + Send {
        self.reported
            .lock()
            .unwrap()
            .push((run_id.to_owned(), finished));
        ready(Ok(()))
    }
}

/// A runtime whose tool asks for one call, makes it, and returns the answer's body.
struct OneCall;

impl ToolRuntime for OneCall {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        exits: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        let asked = Asked {
            sequence: 1,
            endpoint: "notes.create".to_owned(),
            body: work.input.clone(),
        };
        let Ok(Decision::Send(request)) = exits.calls.ask(&work.run_id, &asked).await else {
            return Err(PortError("refused".to_owned()));
        };
        let answer = exits.egress.send(&request, asked.body).await;
        Ok(ToolRun {
            ended: Ended::Returned(Ok(answer.unwrap().body)),
            startup_micros: 5,
        })
    }
}

/// A runtime whose runs end only once all of them have started, so they end only if they run at
/// once.
struct Together(Barrier);

impl ToolRuntime for Together {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        _: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        self.0.wait().await;
        Ok(answered(work))
    }
}

/// A runtime whose runs each end only once the test lets one more end.
#[derive(Clone)]
struct Held(Arc<Semaphore>);

impl Held {
    fn new() -> Self {
        Self(Arc::new(Semaphore::new(0)))
    }
}

impl ToolRuntime for Held {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        _: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        let permit = self.0.acquire().await;
        permit.map_err(|_| PortError("closed".to_owned()))?.forget();
        Ok(answered(work))
    }
}

/// Scripts that each call `add_note` once and end with what it answers.
struct Scripts;

impl ScriptRuntime for Scripts {
    fn component_sha256(&self) -> &'static str {
        "component"
    }

    async fn run<C: ScriptCalls>(
        &self,
        script: &Script,
        calls: C,
        signals: Signals,
    ) -> Result<ScriptRun, PortError> {
        let asked = AskedTool {
            sequence: 1,
            tool: "add_note".to_owned(),
            input: "{}".to_owned(),
        };
        loop {
            let ended = signals.ended();
            match calls.ask(&script.run_id, &asked).await {
                Ok(ToolDecision::Returned(output)) => {
                    return Ok(ScriptRun {
                        ended: ScriptEnded::Returned(output),
                        printed: String::new(),
                        refused: Vec::new(),
                        startup_micros: 1,
                        own_micros: 2,
                    });
                }
                Ok(ToolDecision::Going) => {
                    signals.queue();
                    ended.await;
                }
                other => return Err(PortError(format!("{other:?}"))),
            }
        }
    }
}

/// `conductor`'s answers to a script's tool, which it queues as a run named after the script's own
/// and answers once that was reported.
impl ScriptCalls for FakeWork {
    fn ask(
        &self,
        run_id: &str,
        _: &AskedTool,
    ) -> impl Future<Output = Result<ToolDecision, super::super::ports::NotAsked>> + Send {
        let child = format!("{run_id}-1");
        let reported = self.reported();
        let ended = reported.iter().find(|(run, _)| *run == child);
        ready(Ok(if let Some((_, finished)) = ended {
            ToolDecision::Returned(finished.output.clone())
        } else {
            self.add(Handed::Tool(work(&child)));
            ToolDecision::Going
        }))
    }

    fn ask_together(
        &self,
        _: &str,
        _: &AskedTogether,
    ) -> impl Future<Output = Result<ToolDecision, super::super::ports::NotAsked>> + Send {
        ready(Err(super::super::ports::NotAsked::Refused))
    }
}

fn answered(work: &Work) -> ToolRun {
    ToolRun {
        ended: Ended::Returned(Ok(work.input.clone())),
        startup_micros: 1,
    }
}

#[derive(Clone)]
struct FakeCalls;

impl CallRoute for FakeCalls {
    fn ask(
        &self,
        run_id: &str,
        asked: &Asked,
    ) -> impl Future<Output = Result<Decision, Unanswered>> + Send {
        ready(Ok(Decision::Send(signed(
            run_id,
            asked.sequence,
            ("notes", "create"),
        ))))
    }
}

#[derive(Clone)]
struct FakeEgress;

impl Egress for FakeEgress {
    fn send(
        &self,
        _: &Request,
        body: String,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send {
        ready(Ok(Answer { status: 201, body }))
    }
}

fn work(run_id: &str) -> Work {
    Work {
        run_id: run_id.to_owned(),
        tool: "add_note".to_owned(),
        input: "{\"text\":\"hello\"}".to_owned(),
        tools: Tools::Missing,
    }
}

/// At most `runs` runs at once, within a budget of `memory_runs` runs' memory.
fn bounds(runs: usize, memory_runs: usize) -> Parallelism {
    Parallelism::new(runs, memory_runs * RUN_LIMITS.memory_bytes, RUN_LIMITS).unwrap()
}

fn script(run_id: &str) -> Handed {
    Handed::Script(Script {
        run_id: run_id.to_owned(),
        text: String::new(),
        tools: Vec::new(),
        moment: Moment {
            unix_seconds: 0,
            seed: [0; 32],
        },
        component_sha256: "component".to_owned(),
        component_kept: true,
    })
}

type Runs<T> = Running<Ports<FakeWork, T, FakeCalls, FakeEgress, Scripts, FakeWork>>;

fn running<T: ToolRuntime + 'static>(work: &FakeWork, runtime: T, bounds: Parallelism) -> Runs<T> {
    let ports = Ports {
        work: work.clone(),
        runtime,
        exits: Exits {
            calls: FakeCalls,
            egress: FakeEgress,
        },
        scripts: Scripts,
        script_calls: work.clone(),
    };
    Running::new(ports, bounds)
}

/// Waits, within `BOUND`, for `count` runs of `running` to end.
async fn ended<T: ToolRuntime + 'static>(running: &mut Runs<T>, count: usize) {
    let ending = async {
        for _ in 0..count {
            running.ended().await;
        }
    };
    assert!(
        tokio::time::timeout(BOUND, ending).await.is_ok(),
        "{count} runs did not end"
    );
}

#[tokio::test]
async fn without_work_it_does_nothing() {
    let work = FakeWork::default();
    let mut running = running(&work, OneCall, bounds(4, 4));
    assert_eq!(running.take().await.unwrap(), 0);
    assert_eq!(running.in_flight(), 0);
    assert_eq!(work.reported(), []);
}

#[tokio::test]
async fn runs_the_tool_and_reports_its_output() {
    let work = FakeWork::queue(1);
    let mut running = running(&work, OneCall, bounds(4, 4));
    assert_eq!(running.take().await.unwrap(), 1);
    ended(&mut running, 1).await;
    let reported = work.reported();
    let (run, finished) = &reported[0];
    assert_eq!(run, "run-0");
    assert_eq!(finished.outcome, Outcome::Succeeded);
    assert_eq!(finished.output, "{\"text\":\"hello\"}");
    assert_eq!(finished.startup_micros, 5);
    assert_eq!(running.in_flight(), 0);
}

/// Quality attribute 10: at least 50 tool calls running at once in one project.
#[tokio::test]
async fn as_many_runs_as_the_bounds_admit_are_in_flight_at_once() {
    const AT_ONCE: usize = 50;
    let work = FakeWork::queue(AT_ONCE);
    let runtime = Together(Barrier::new(AT_ONCE));
    let mut running = running(&work, runtime, bounds(AT_ONCE, AT_ONCE));
    assert_eq!(running.take().await.unwrap(), AT_ONCE);
    assert_eq!(running.in_flight(), AT_ONCE);
    ended(&mut running, AT_ONCE).await;
    let reported = work.reported();
    assert_eq!(reported.len(), AT_ONCE);
    assert!(
        reported
            .iter()
            .all(|(_, finished)| finished.outcome == Outcome::Succeeded)
    );
}

#[tokio::test]
async fn a_run_past_the_runs_or_the_memory_bound_waits_and_starts_once_one_ends() {
    for bounds in [bounds(2, 8), bounds(8, 2)] {
        let work = FakeWork::queue(3);
        let runtime = Held::new();
        let mut running = running(&work, runtime.clone(), bounds);
        assert_eq!(running.take().await.unwrap(), 2);
        assert_eq!(running.take().await.unwrap(), 0);
        assert_eq!(work.asked(), 2, "the third run was asked for with no room");
        assert_eq!(work.reported(), []);
        runtime.0.add_permits(1);
        ended(&mut running, 1).await;
        assert_eq!(running.take().await.unwrap(), 1);
        assert_eq!(work.asked(), 3);
        runtime.0.add_permits(2);
        ended(&mut running, 2).await;
        let reported = work.reported();
        assert_eq!(reported.len(), 3);
        assert!(
            reported
                .iter()
                .all(|(_, finished)| finished.outcome == Outcome::Succeeded)
        );
    }
}

#[tokio::test]
async fn scripts_that_wait_for_tools_leave_the_tools_their_places() {
    let work = FakeWork::default();
    for script in 0..=SCRIPTS_AT_ONCE {
        work.add(self::script(&format!("script-{script}")));
    }
    let mut running = running(&work, OneCall, bounds(1, 1));
    assert_eq!(running.take().await.unwrap(), SCRIPTS_AT_ONCE);
    let ending = async {
        while work.reported().len() < 2 * (SCRIPTS_AT_ONCE + 1) {
            running.ended().await;
            running.take().await.unwrap();
        }
    };
    assert!(tokio::time::timeout(BOUND, ending).await.is_ok());
    let reported = work.reported();
    let scripts = reported
        .iter()
        .filter(|(run, _)| !run.ends_with("-1") || run == "script-1");
    for (run, finished) in scripts {
        assert_eq!(finished.outcome, Outcome::Succeeded, "{run}");
    }
}

/// A runtime whose runs each find a unit away.
struct Lost;

impl ToolRuntime for Lost {
    fn run<C: CallRoute, E: Egress>(
        &self,
        _: &Work,
        _: Exits<C, E>,
    ) -> impl Future<Output = Result<ToolRun, PortError>> + Send {
        ready(Ok(ToolRun {
            ended: Ended::Stopped(Stop::Lost),
            startup_micros: 1,
        }))
    }
}

/// `conductor` hands out again a run it is not told of, so only those in flight are told, again and
/// again.
#[tokio::test(start_paused = true)]
async fn the_runs_in_flight_are_told_again_and_again_until_they_end() {
    let work = FakeWork::queue(1);
    let runtime = Held::new();
    let mut running = running(&work, runtime.clone(), bounds(2, 2));
    running.take().await.unwrap();
    assert!(work.held.lock().unwrap().is_empty());
    for told in 1..=2 {
        tokio::time::advance(HOLD_AGAIN).await;
        running.take().await.unwrap();
        running.take().await.unwrap();
        assert_eq!(*work.held.lock().unwrap(), vec![["run-0"]; told]);
    }
    runtime.0.add_permits(1);
    ended(&mut running, 1).await;
    tokio::time::advance(HOLD_AGAIN).await;
    running.take().await.unwrap();
    assert_eq!(work.held.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_run_that_finds_a_unit_away_reports_nothing_and_is_let_go_of() {
    let work = FakeWork::queue(1);
    let mut running = running(&work, Lost, bounds(2, 2));
    running.take().await.unwrap();
    ended(&mut running, 1).await;
    tokio::time::advance(HOLD_AGAIN).await;
    running.take().await.unwrap();
    assert_eq!(work.reported(), []);
    assert!(work.held.lock().unwrap().is_empty());
}
