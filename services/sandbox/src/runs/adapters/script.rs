//! An agent's scripts, run by `CPython` as one WebAssembly component that comes in `sandbox`'s image:
//! compiled the first time one of the project's scripts needs it and kept as a tool's component is.
//! Each attempt goes in a fresh store and instance of its own, cut at its limits, and reaches only
//! the agent's tools, through `conductor`, and the little of a system that `system` answers.

mod host;
mod system;
mod turns;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::de::IgnoredAny;
use tokio::sync::OnceCell;
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Engine, Store, Trap};

use super::super::domain::{Script as Work, ScriptEnded, ScriptLimits, ScriptRun, ScriptStop};
use super::super::ports::{PortError, ScriptCalls, ScriptComponents, ScriptRuntime, Signals};
use super::kept::Kept;
use super::limits::Bounded;
use host::{Script, ScriptHost, Tool, Waited};
use system::System;
use turns::Turns;

/// What the file of a component's SHA-256 adds to the component's own name.
const SHA256_SUFFIX: &str = ".sha256";
/// The most bytes a script hands this process in one call, over the largest text the component
/// gives, so code that calls the host by itself takes no more of the memory outside its limit.
const TAKEN_MAX_BYTES: usize = 1024 * 1024;
/// How often a component is sent or read before the script ends for it, and the wait between.
const TRIES: u32 = 3;
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// The component of `sandbox`'s image that runs scripts: its file and its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptComponent {
    path: PathBuf,
    pub sha256: String,
}

impl ScriptComponent {
    /// The component in the file `path`, by the SHA-256 the build wrote beside it.
    pub fn at(path: &Path) -> Result<Self, PortError> {
        let mut beside = path.as_os_str().to_owned();
        beside.push(SHA256_SUFFIX);
        let sha256 = std::fs::read_to_string(beside).unwrap_or_default();
        if !protocol::is_sha256(&sha256) {
            return Err(PortError(format!(
                "`{}` has no SHA-256 beside it",
                path.display()
            )));
        }
        Ok(Self {
            path: path.to_owned(),
            sha256,
        })
    }
}

/// Where a project's compiled components of scripts are kept: the image's, and apart from it the one
/// a script of an earlier build of the engine goes on with, so neither replaces the other.
pub struct KeptScripts {
    pub current: Kept,
    pub earlier: Kept,
}

pub struct PythonRuntime<S> {
    engine: Engine,
    component: ScriptComponent,
    kept: KeptScripts,
    source: S,
    limits: ScriptLimits,
    turns: Turns,
    loaded: OnceCell<Component>,
}

impl<S: ScriptComponents> PythonRuntime<S> {
    /// The runtime of a project's scripts on `component`, compiled once and kept in `kept`, each
    /// attempt within `limits`; `source` keeps it for a script that waits, and gives back the one a
    /// script of another build began with.
    pub fn new(
        component: ScriptComponent,
        (kept, source): (KeptScripts, S),
        limits: ScriptLimits,
    ) -> Result<Self, wasmtime::Error> {
        Ok(Self {
            engine: super::engine::ticking()?,
            component,
            kept,
            source,
            limits,
            turns: Turns::here(),
            loaded: OnceCell::new(),
        })
    }

    /// The component, compiled or taken from its kept file by the first script, on a blocking
    /// thread while the runs beside it go on.
    async fn loaded(&self) -> Result<Component, PortError> {
        let loading = || async {
            let (engine, kept) = (self.engine.clone(), self.kept.current.clone());
            let component = self.component.clone();
            tokio::task::spawn_blocking(move || load(&engine, &kept, &component))
                .await
                .map_err(|_| not_loaded())?
        };
        self.loaded.get_or_try_init(loading).await.cloned()
    }

    /// The component of `sha256` an earlier build of the engine ran `run_id` on, from its kept file
    /// or, once its bytes have that SHA-256, as `conductor` keeps it; `None` when none is kept, or
    /// this engine cannot run it.
    async fn earlier(&self, run_id: &str, sha256: &str) -> Result<Option<Component>, PortError> {
        let (engine, kept) = (self.engine.clone(), self.kept.earlier.clone());
        if let Some(found) = kept.find(&engine, sha256) {
            return Ok(Some(found));
        }
        let Some(bytes) = tried(|| self.source.kept(run_id)).await? else {
            return Ok(None);
        };
        if crate::digest::sha256(&bytes) != sha256 {
            return Ok(None);
        }
        let sha256 = sha256.to_owned();
        tokio::task::spawn_blocking(move || kept.compile(&engine, &sha256, &bytes).ok())
            .await
            .map_err(|_| not_loaded())
    }

    /// The component `work` runs on, with a linker of what it may reach: the image's, or the one of
    /// an earlier build; `None` when that is not to be had, or asks for what this engine lacks.
    async fn ready<C: ScriptCalls>(
        &self,
        work: &Work,
    ) -> Result<Option<(Component, Linker<ScriptHost<C>>)>, PortError> {
        let earlier = work.component_sha256 != self.component.sha256;
        let component = if earlier {
            let found = self.earlier(&work.run_id, &work.component_sha256).await?;
            let Some(component) = found else {
                return Ok(None);
            };
            component
        } else {
            self.loaded().await?
        };
        let mut linker = Linker::new(&self.engine);
        let ready =
            host::add_to_linker::<_, HasSelf<_>>(&mut linker, |host: &mut ScriptHost<C>| host)
                .and_then(|()| system::link(&self.engine, &mut linker, &component));
        if earlier {
            let runs = ready.is_ok()
                && linker
                    .instantiate_pre(&component)
                    .is_ok_and(|script| host::ScriptPre::new(script).is_ok());
            return Ok(runs.then_some((component, linker)));
        }
        ready.map_err(|_| not_loaded())?;
        Ok(Some((component, linker)))
    }

    /// Has the image's component kept for the script `work`, which waits, unless `conductor` keeps
    /// it already.
    async fn keep(&self, work: &Work) -> Result<(), PortError> {
        if work.component_kept {
            return Ok(());
        }
        let bytes = tokio::fs::read(&self.component.path)
            .await
            .map_err(|_| not_loaded())?;
        tried(|| self.source.keep(&work.run_id, bytes.clone())).await
    }

    /// A fresh store for one attempt at `work`, within this runtime's limits from now.
    fn store<C: ScriptCalls>(
        &self,
        work: &Work,
        (calls, signals): (C, Signals),
        clock: &OwnTime,
    ) -> Store<ScriptHost<C>> {
        let host = ScriptHost {
            run_id: work.run_id.clone(),
            calls,
            signals,
            system: System::at(work.moment),
            memory: Bounded::new(self.limits.memory_bytes),
            limits: self.limits,
            waited: Arc::clone(&clock.waited),
            place: self.turns.place(),
            made: 0,
            printed: String::new(),
            printed_bytes: 0,
            refused: Vec::new(),
            stopped: None,
        };
        let mut store = Store::new(&self.engine, host);
        store.limiter(|host| &mut host.memory);
        store.set_hostcall_fuel(TAKEN_MAX_BYTES);
        let (clock, limit) = (
            clock.clone(),
            Duration::from_millis(self.limits.time_millis),
        );
        let place = store.data().place.clone();
        super::engine::cut(
            &mut store,
            move || clock.spent() < limit,
            move || {
                let place = place.clone();
                async move {
                    tokio::task::yield_now().await;
                    place.take().await;
                }
            },
        );
        store
    }
}

/// What `act` gives, tried again when `conductor` could not be asked for a moment.
async fn tried<T, F>(act: impl Fn() -> F) -> Result<T, PortError>
where
    F: Future<Output = Result<T, PortError>>,
{
    for _ in 1..TRIES {
        if let Ok(done) = act().await {
            return Ok(done);
        }
        tokio::time::sleep(TRY_AGAIN).await;
    }
    act().await
}

/// `component` from its kept file, or from its own, once its bytes have its SHA-256.
fn load(engine: &Engine, kept: &Kept, component: &ScriptComponent) -> Result<Component, PortError> {
    if let Some(found) = kept.find(engine, &component.sha256) {
        return Ok(found);
    }
    let bytes = std::fs::read(&component.path).map_err(|_| not_loaded())?;
    if crate::digest::sha256(&bytes) != component.sha256 {
        return Err(not_loaded());
    }
    kept.compile(engine, &component.sha256, &bytes)
        .map_err(|_| not_loaded())
}

fn not_loaded() -> PortError {
    PortError("the component that runs scripts could not be loaded".to_owned())
}

/// An attempt's own time: since it began, without its waits for tools.
#[derive(Clone)]
struct OwnTime {
    began: Instant,
    waited: Waited,
}

impl OwnTime {
    fn starting() -> Self {
        Self {
            began: Instant::now(),
            waited: Arc::new(AtomicU64::new(0)),
        }
    }

    fn spent(&self) -> Duration {
        let waited = Duration::from_micros(self.waited.load(Ordering::Relaxed));
        self.began.elapsed().saturating_sub(waited)
    }
}

impl<S: ScriptComponents> ScriptRuntime for PythonRuntime<S> {
    fn component_sha256(&self) -> &str {
        &self.component.sha256
    }

    async fn run<C: ScriptCalls>(
        &self,
        work: &Work,
        calls: C,
        signals: Signals,
    ) -> Result<ScriptRun, PortError> {
        let asked = Instant::now();
        let Some((component, linker)) = self.ready(work).await? else {
            return Ok(engine_changed());
        };
        let clock = OwnTime::starting();
        let mut store = self.store(work, (calls, signals), &clock);
        let tools: Vec<Tool> = work.tools.iter().map(tool).collect();
        let mut startup_micros = 0;
        store.data().place.clone().take().await;
        let ran = match Script::instantiate_async(&mut store, &component, &linker).await {
            Ok(script) => {
                startup_micros = micros(asked.elapsed());
                script.call_run(&mut store, &tools, &work.text).await
            }
            Err(error) => Err(error),
        };
        let own_micros = micros(clock.spent());
        let host = store.into_data();
        host.place.leave();
        let ended = ended_as(ran, &host);
        if ended == ScriptEnded::Stopped(ScriptStop::Waiting) {
            self.keep(work).await?;
        }
        Ok(ScriptRun {
            ended,
            printed: host.printed,
            refused: host.refused,
            startup_micros,
            own_micros,
        })
    }
}

/// The end of a script whose component is not to be had, before its first line.
fn engine_changed() -> ScriptRun {
    ScriptRun {
        ended: ScriptEnded::Stopped(ScriptStop::EngineChanged),
        printed: String::new(),
        refused: Vec::new(),
        startup_micros: 0,
        own_micros: 0,
    }
}

fn tool(tool: &super::super::domain::ScriptTool) -> Tool {
    Tool {
        name: tool.name.clone(),
        fields: tool.fields.clone(),
        description: tool.description.clone(),
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// What `script`'s `run` gives: the script's value, or its own error.
type Ran = wasmtime::Result<Result<String, host::Failure>>;

/// How the attempt that gave `ran` ended. A limit reached ends it whatever it gave.
fn ended_as<C>(ran: Ran, host: &ScriptHost<C>) -> ScriptEnded {
    if let Some(stop) = stop_of(&ran, host) {
        return ScriptEnded::Stopped(stop);
    }
    match ran {
        Ok(Ok(value)) if serde_json::from_str::<IgnoredAny>(&value).is_ok() => {
            ScriptEnded::Returned(value)
        }
        Ok(Err(failure)) => ScriptEnded::Failed {
            message: failure.message,
            line: failure.line,
        },
        Ok(Ok(_)) | Err(_) => ScriptEnded::Failed {
            message: "the script stopped with an error".to_owned(),
            line: None,
        },
    }
}

/// What stopped the attempt that gave `ran`, if anything did.
fn stop_of<C>(ran: &Ran, host: &ScriptHost<C>) -> Option<ScriptStop> {
    if host.stopped.is_some() {
        return host.stopped;
    }
    if host.memory.reached {
        return Some(ScriptStop::Memory);
    }
    match ran {
        Ok(Ok(value)) if value.len() + host.printed_bytes > host.limits.output_bytes => {
            Some(ScriptStop::Output)
        }
        Err(error) if matches!(error.downcast_ref(), Some(Trap::Interrupt)) => {
            Some(ScriptStop::Time)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
