//! Running a project's runs at once: take each while one more is admitted, run its tool or its
//! script as a task of its own, and report how it ended as soon as it ends.

use std::collections::HashSet;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::task::JoinSet;

use super::domain::{Admission, Finished, Handed, Parallelism, SCRIPTS_AT_ONCE, Script, Work};
use super::ports::{
    CallRoute, Egress, Exits, PortError, ScriptCalls, ScriptRuntime, Signals, ToolRuntime,
    WorkSource,
};

/// How often `conductor` is told which runs are in flight.
const HOLD_AGAIN: Duration = Duration::from_secs(protocol::HOLD_AGAIN_SECONDS as u64);

/// The ports running work needs, apart so the use case takes them as one.
pub struct Ports<W, T, C, E, S, D> {
    pub work: W,
    pub runtime: T,
    pub exits: Exits<C, E>,
    /// Where scripts run, and what runs each tool they call.
    pub scripts: S,
    pub script_calls: D,
}

/// A project process's runs in flight, each a task of its own, within its bounds; its scripts have
/// one of their own, so those that wait for a tool never keep its run from starting.
pub struct Running<P> {
    ports: Arc<P>,
    admission: Admission,
    tools: JoinSet<()>,
    scripts: JoinSet<()>,
    signals: Signals,
    held: Held,
    /// When `conductor` last took which runs are in flight.
    told: tokio::time::Instant,
}

/// The runs in flight, by id.
#[derive(Clone, Default)]
struct Held(Arc<Mutex<HashSet<String>>>);

impl Held {
    /// What `act` gives of the runs in flight.
    fn with<T>(&self, act: impl FnOnce(&mut HashSet<String>) -> T) -> T {
        act(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<W, T, C, E, S, D> Running<Ports<W, T, C, E, S, D>>
where
    W: WorkSource + 'static,
    T: ToolRuntime + 'static,
    C: CallRoute,
    E: Egress,
    S: ScriptRuntime + 'static,
    D: ScriptCalls,
{
    pub fn new(ports: Ports<W, T, C, E, S, D>, bounds: Parallelism) -> Self {
        Self {
            ports: Arc::new(ports),
            admission: Admission::new(bounds),
            tools: JoinSet::new(),
            scripts: JoinSet::new(),
            signals: Signals::default(),
            held: Held::default(),
            told: tokio::time::Instant::now(),
        }
    }

    /// Frees the room of every run that ended, then takes runs from `conductor` while one more is
    /// admitted, each started as a task of its own; how many it took. A run that is not admitted
    /// is not asked for, so it stays queued in `conductor` until one ends.
    ///
    /// # Errors
    ///
    /// When `conductor` could not be asked; the runs taken before keep running.
    pub async fn take(&mut self) -> Result<usize, PortError> {
        while self.tools.try_join_next().is_some() {
            self.admission.release();
        }
        while self.scripts.try_join_next().is_some() {}
        self.hold().await;
        let mut taken = 0;
        while self.admission.admit() {
            let ports = Arc::clone(&self.ports);
            let room = self.scripts.len() < SCRIPTS_AT_ONCE;
            let scripts = room.then(|| ports.scripts.component_sha256());
            match ports.work.next(scripts).await {
                Ok(Some(handed)) => self.start(handed),
                nothing => {
                    self.admission.release();
                    return nothing.map(|_| taken);
                }
            }
            taken += 1;
        }
        Ok(taken)
    }

    /// Tells `conductor`, once every `HOLD_AGAIN`, which runs are in flight, so none is taken for lost
    /// and handed out again; told in vain, the next round tells it again.
    async fn hold(&mut self) {
        if self.told.elapsed() < HOLD_AGAIN {
            return;
        }
        let runs: Vec<String> = self.held.with(|held| held.iter().cloned().collect());
        if runs.is_empty() || self.ports.work.hold(&runs).await.is_ok() {
            self.told = tokio::time::Instant::now();
        }
    }

    /// Starts `handed` as a task of its own. A script gives back the place it was admitted in.
    fn start(&mut self, handed: Handed) {
        let (ports, signals) = (Arc::clone(&self.ports), self.signals.clone());
        match handed {
            Handed::Tool(work) => {
                let held = self.holding(&work.run_id);
                let running = async move { run_one(&ports, work).await };
                self.tools.spawn(telling(signals, held, running));
            }
            Handed::Script(script) => {
                self.admission.release();
                let told = signals.clone();
                let held = self.holding(&script.run_id);
                let running = async move { run_script(&ports, script, told).await };
                self.scripts.spawn(telling(signals, held, running));
            }
        }
    }

    /// Notes that `run` is in flight, and what lets go of it.
    fn holding(&self, run: &str) -> impl FnOnce() + Send + use<W, T, C, E, S, D> {
        let (held, run) = (self.held.clone(), run.to_owned());
        held.with(|held| held.insert(run.clone()));
        move || {
            held.with(|held| held.remove(&run));
        }
    }

    /// Waits for a run in flight to end, and frees its room, or for a script to queue a tool; with
    /// none in flight, it never returns.
    pub async fn ended(&mut self) {
        tokio::select! {
            Some(_) = self.tools.join_next() => self.admission.release(),
            Some(_) = self.scripts.join_next() => {}
            () = self.signals.queued() => {}
        }
    }

    /// How many runs are in flight.
    pub fn in_flight(&self) -> usize {
        self.admission.in_flight() + self.scripts.len()
    }
}

/// `running`, a run and its report, after which the scripts that wait for a tool are told one ended.
/// A run that ends with no report `conductor` took is lost: nobody holds it from then on, so it is
/// handed out again.
async fn telling(
    signals: Signals,
    let_go: impl FnOnce() + Send,
    running: impl Future<Output = Result<(), PortError>> + Send,
) {
    let _reported = running.await;
    let_go();
    signals.end();
}

/// Runs `work`'s tool and reports how its attempt ended, with its time from taking it.
///
/// A tool that cannot be loaded, fails, or is stopped at its limits fails its run; one stopped at a call
/// reports what that call says, and only one that found another unit away reports nothing.
async fn run_one<W: WorkSource, T: ToolRuntime, C: CallRoute, E: Egress, S, D>(
    ports: &Ports<W, T, C, E, S, D>,
    work: Work,
) -> Result<(), PortError> {
    let taken = Instant::now();
    let ran = ports.runtime.run(&work, ports.exits.clone()).await;
    let run_micros = u64::try_from(taken.elapsed().as_micros()).unwrap_or(u64::MAX);
    let finished = match ran {
        Ok(run) => Finished::of(run, run_micros),
        Err(failure) => Some(Finished::failed(&failure.0, run_micros)),
    };
    match finished {
        Some(finished) => ports.work.report(&work.run_id, finished).await,
        None => Ok(()),
    }
}

/// Runs `script` and reports how its attempt ended, with its own time. One that cannot be run fails,
/// so a script handed out is always reported.
async fn run_script<W: WorkSource, T, C, E, S: ScriptRuntime, D: ScriptCalls>(
    ports: &Ports<W, T, C, E, S, D>,
    script: Script,
    signals: Signals,
) -> Result<(), PortError> {
    let calls = ports.script_calls.clone();
    let finished = match ports.scripts.run(&script, calls, signals).await {
        Ok(run) => Finished::of_script(run),
        Err(failure) => Finished::failed_script(&failure.0),
    };
    ports.work.report(&script.run_id, finished).await
}

#[cfg(test)]
mod tests;
