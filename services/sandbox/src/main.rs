//! The isolated runner. Its main process runs as root, asks `conductor` which projects have work,
//! with `sandbox`'s key to it, and starts one process per project, `sandbox project <id>`, the same
//! binary, behind walls of its own (`walls`) and under a user of its own, with only the settings it reads, handing it its project's keys
//! on its standard input: the one that tags its kept components, and its project's own key to
//! `conductor`, which it sends on every call of the work API and which `conductor` takes on no
//! other project's routes. A project process asks for the project's runs while its bounds admit one
//! more, and for its next build: each run's tool runs at once beside the others, in an instance of
//! its own of the WebAssembly component its version's build kept, within its time and memory
//! limits, and each call it makes leaves through `egress` only once `conductor` lets it. It loads
//! each version's component once, from the kept compiled one that key tags, or read from
//! `conductor`, checked against the SHA-256 the run names, compiled and kept. A build, beside the
//! runs, compiles a version's bundle with no network, reads its manifest with nothing granted, and
//! sends the component to `conductor` before its result. It reports each result as it ends, exits
//! once its project has been idle a while with no run in flight and no build under way, and accepts
//! no connection.

mod builds;
mod conductor;
mod config;
mod digest;
mod keys;
mod limits;
mod project;
mod runs;
mod supervisor;
mod walls;
mod wasm;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use link::{Authority, Link};

use crate::config::{Config, Supervising};
use crate::keys::{ConductorRoot, Key, ProjectKeys};
use crate::project::{Builds, IDLE_LIMIT, Runs};
use builds::{ComponentReader, ConductorBuilds, NodeCompiler, WasmtimeComponentKeeper};
use runs::{
    ComponentRuntime, ConductorCalls, ConductorComponents, ConductorScriptCalls, ConductorWork,
    EgressGate, Exits, Kept, KeptScripts, PythonRuntime, RUN_LIMITS, Running, SCRIPT_LIMITS,
    ScriptComponent,
};
use supervisor::{ConductorIndex, ConductorRecord, Lodging, PROVEN, Processes};
use walls::{ENCLOSED, WARDEN};

/// A project's runs, each within its kind's limits, as many at once as `config` admits.
type ProjectRuns = Running<
    runs::Ports<
        ConductorWork,
        ComponentRuntime<ConductorComponents>,
        ConductorCalls,
        EgressGate,
        PythonRuntime<ConductorComponents>,
        ConductorScriptCalls,
    >,
>;
/// A project's builds.
type ProjectBuilds =
    builds::Ports<ConductorBuilds, NodeCompiler, ComponentReader, WasmtimeComponentKeeper>;

impl Runs for ProjectRuns {
    async fn take_admitted(&mut self) -> bool {
        matches!(self.take().await, Ok(taken) if taken > 0)
    }

    async fn one_ended(&mut self) {
        self.ended().await;
    }

    fn any_in_flight(&self) -> bool {
        self.in_flight() > 0
    }
}

impl Builds for ProjectBuilds {
    async fn build_next(&self) -> bool {
        matches!(builds::build_next(self).await, Ok(true))
    }
}

/// The clients of `conductor` and `egress` a process reaches them with, each built once and shared
/// by everything the process runs, trusting only the installation's authority.
struct Units {
    conductor: Link,
    egress: Link,
}

impl Units {
    /// The clients, `conductor`'s sending `key`, the process's own key to it.
    fn new(config: &Config, key: &str) -> anyhow::Result<Self> {
        let authority = Authority::read(&config.authority)?;
        Ok(Self {
            conductor: Link::internal_at(
                &config.conductor_url,
                &authority,
                config.conductor_socket.as_deref(),
            )?
            .with_key(key),
            egress: Link::internal_at(
                &config.egress_url,
                &authority,
                config.egress_socket.as_deref(),
            )?,
        })
    }
}

/// What a project's process reads beside the image's programs and its own folders: what it runs, the
/// compiler of its builds with what it needs, the component its scripts run on, and the authority it
/// trusts.
fn read_by_a_project(config: &Config, program: &Path) -> Vec<PathBuf> {
    let compiler = config.compiler.parent().unwrap_or(&config.compiler);
    // The component that runs scripts and its SHA-256 and the notices of its parts.
    let script = config.script.parent().unwrap_or(&config.script);
    [
        program,
        compiler,
        script,
        &config.node,
        &config.wit,
        &config.authority,
    ]
    .map(Path::to_path_buf)
    .to_vec()
}

/// The main process: one round per poll, each starting a process for every project with work and
/// none running, each under a user no process had since this start. Its key is drawn anew at each
/// start, and it empties the kept components' folder and the processes' homes before it starts any
/// project process, and raises every wall once around nothing, or refuses to start. It alone holds `sandbox`'s key to `conductor`.
async fn supervise(config: &Config, supervising: Supervising) -> anyhow::Result<()> {
    let Supervising {
        conductor_key,
        homes,
        program,
        passed,
    } = supervising;
    for folder in [&config.compiled, &homes] {
        Kept::empty(folder).map_err(|error| {
            anyhow::anyhow!("`{}` could not be emptied: {error}", folder.display())
        })?;
    }
    let root =
        ConductorRoot::new(&conductor_key).ok_or_else(|| anyhow::anyhow!("no key to conductor"))?;
    let itself = std::env::current_exe()?;
    let program = program.unwrap_or_else(|| itself.clone());
    let lodging = Lodging {
        compiled: config.compiled.clone(),
        homes,
        read: read_by_a_project(config, &program),
        program,
        units: supervisor::Units {
            conductor: config.conductor_url.clone(),
            egress: config.egress_url.clone(),
        },
        settings: passed,
    };
    let conductor = Units::new(config, &conductor_key)?.conductor;
    let mut ports = supervisor::Ports {
        index: ConductorIndex::new(conductor.clone()),
        record: ConductorRecord::new(conductor),
        workers: Processes::new(itself, (Key::drawn()?, root), lodging, supervisor::users()),
    };
    ports.workers.proven().await?;
    loop {
        // An error leaves the work where conductor holds it; the next round asks again.
        let _started = supervisor::supervise(&mut ports).await;
        supervisor::report(&mut ports).await;
        tokio::time::sleep(config.poll).await;
    }
}

/// The runs of `project`, which is a checked id, its compiled components in `kept`, asking
/// `conductor` and `egress` through `units`.
fn project_runs(
    config: &Config,
    project: &str,
    kept: Kept,
    units: &Units,
) -> anyhow::Result<ProjectRuns> {
    let scripts = PythonRuntime::new(
        ScriptComponent::at(&config.script)?,
        (
            KeptScripts {
                current: kept.inside("scripts"),
                earlier: kept.inside("scripts/earlier"),
            },
            ConductorComponents::new(units.conductor.clone(), project),
        ),
        SCRIPT_LIMITS,
    )?;
    let components = ConductorComponents::new(units.conductor.clone(), project);
    let ports = runs::Ports {
        work: ConductorWork::new(units.conductor.clone(), project),
        runtime: ComponentRuntime::new(components, kept, RUN_LIMITS)?,
        exits: Exits {
            calls: ConductorCalls::new(units.conductor.clone(), project),
            egress: EgressGate::new(units.egress.clone()),
        },
        scripts,
        script_calls: ConductorScriptCalls::new(units.conductor.clone(), project),
    };
    Ok(Running::new(ports, config.parallelism))
}

/// The builds of `project`, which is a checked id, asked of `conductor` through `client`; what they
/// compile stays in `kept`, for its runs.
fn project_builds(
    config: Config,
    project: &str,
    kept: Kept,
    client: Link,
) -> anyhow::Result<ProjectBuilds> {
    Ok(builds::Ports {
        builds: ConductorBuilds::new(client, project),
        compiler: NodeCompiler {
            node: config.node,
            script: config.compiler,
            wit: config.wit,
            home: config.home,
            limit: builds::COMPILE_LIMIT,
        },
        reader: ComponentReader::new()?,
        keeper: WasmtimeComponentKeeper::new(kept),
    })
}

/// A project process: its runs and builds at once, until both have been idle for `IDLE_LIMIT`. It
/// starts only with its project's keys on its standard input.
async fn work(config: Config, project: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        protocol::is_uuid(project),
        "`{project}` is not a project id"
    );
    let keys = ProjectKeys::read(std::io::stdin().lock())
        .map_err(|error| anyhow::anyhow!("no project keys on the standard input: {error}"))?;
    let project = project.to_ascii_lowercase();
    let poll = config.poll;
    let bearer = keys.conductor.bearer();
    let units = Units::new(&config, &bearer)?;
    let kept = Kept::new(config.compiled.join(&project), keys.kept);
    let runs = project_runs(&config, &project, kept.clone(), &units)?;
    let builds = project_builds(config, &project, kept, units.conductor)?;
    project::serve(runs, &builds, poll, IDLE_LIMIT).await;
    Ok(())
}

/// The processes that serve: the main one, or `project`'s.
#[tokio::main]
async fn serve(project: Option<&str>) -> anyhow::Result<()> {
    let settings = ::config::environment();
    let config = Config::read(&settings)?;
    match project {
        None => {
            limits::raise_open_files()?;
            supervise(&config, Supervising::read(&settings)?).await
        }
        Some(project) => work(config, project).await,
    }
}

/// The walls stand before any thread starts, since a process that has its own list of processes
/// for its children may start no more threads.
fn main() -> anyhow::Result<ExitCode> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        [] => serve(None)?,
        ["project", project] => serve(Some(project))?,
        [command @ (WARDEN | ENCLOSED), plan] => return walls::stand(command, plan),
        [PROVEN] => {}
        _ => anyhow::bail!("use `sandbox`, or `sandbox project <id>`"),
    }
    Ok(ExitCode::SUCCESS)
}
