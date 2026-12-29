//! Running a project's runs at once: take each while one more is admitted, run its tool or its
//! script as a task of its own, and report how it ended as soon as it ends.

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use tokio::task::JoinSet;

use super::domain::{Admission, Finished, Handed, Parallelism, SCRIPTS_AT_ONCE, Script, Work};
use super::ports::{
    CallRoute, Egress, Exits, PortError, ScriptCalls, ScriptRuntime, Signals, ToolRuntime,
    WorkSource,
};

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

    /// Starts `handed` as a task of its own. A script gives back the place it was admitted in.
    fn start(&mut self, handed: Handed) {
        let (ports, signals) = (Arc::clone(&self.ports), self.signals.clone());
        match handed {
            Handed::Tool(work) => {
                let running = async move { run_one(&ports, work).await };
                self.tools.spawn(telling(signals, running));
            }
            Handed::Script(script) => {
                self.admission.release();
                let told = signals.clone();
                let running = async move { run_script(&ports, script, told).await };
                self.scripts.spawn(telling(signals, running));
            }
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
/// A report that fails leaves the run where `conductor` holds it.
async fn telling(signals: Signals, running: impl Future<Output = Result<(), PortError>> + Send) {
    let _reported = running.await;
    signals.end();
}

/// Runs `work`'s tool and reports how its attempt ended, with its time from taking it.
///
/// A tool that cannot be loaded, fails, or is stopped at its limits fails its run, so a run handed
/// out is always reported; one stopped at a call reports what that call says.
async fn run_one<W: WorkSource, T: ToolRuntime, C: CallRoute, E: Egress, S, D>(
    ports: &Ports<W, T, C, E, S, D>,
    work: Work,
) -> Result<(), PortError> {
    let taken = Instant::now();
    let ran = ports.runtime.run(&work, ports.exits.clone()).await;
    let run_micros = u64::try_from(taken.elapsed().as_micros()).unwrap_or(u64::MAX);
    let finished = match ran {
        Ok(run) => Finished::of(run, run_micros),
        Err(failure) => Finished::failed(&failure.0, run_micros),
    };
    ports.work.report(&work.run_id, finished).await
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
