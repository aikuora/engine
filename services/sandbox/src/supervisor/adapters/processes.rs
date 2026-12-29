//! Project processes, each behind the walls a warden of its own raises (`walls`): this same binary,
//! run as `sandbox project <id>`, or the program the settings name, under a user no other process
//! ever had, with no capability. It finds only the image's programs, the compiler, the tool
//! interface, the installation's authority, a Unix socket to `conductor` and one to `egress`, whose
//! connections this process carries, and the two folders it owns: its project's kept one,
//! given to its user at each start with mode 0700, and a home of its own. It gets only the settings
//! a project process reads, and its project's keys on its standard input, which then closes, so no
//! key is in an argument, the environment or a file: the key that tags its kept components, then its
//! project's own key to `conductor`. Each exits once its project has been idle a while, its warden
//! with it, and its home is removed once it exited.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _, lchown};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use link::Carrier;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::UnixListener;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Semaphore;

use super::super::ports::{PortError, Workers};
use crate::keys::{ConductorRoot, Key, ProjectKeys};
use crate::walls::{Plan, Tally, WARDEN};

/// A kept folder's and a home's mode: its user's alone.
const OWN: u32 = 0o700;
/// The mode of the folder of a process's sockets and of each one: root's, which every process may
/// reach, though each finds only its own.
const REACHED: u32 = 0o755;
const ANSWERS: u32 = 0o666;
/// The settings that name a project process's sockets, one to each unit.
pub const CONDUCTOR_SOCKET: &str = "AIKUORA_SANDBOX_CONDUCTOR_SOCKET";
pub const EGRESS_SOCKET: &str = "AIKUORA_SANDBOX_EGRESS_SOCKET";
/// The name of each socket in its folder.
const TO_CONDUCTOR: &str = "conductor";
const TO_EGRESS: &str = "egress";
/// How many connections a project's process may hold at once, to both units together: two for each
/// of its default runs, and as many to spare.
const CONNECTIONS_MAX: usize = 256;
/// The command of this binary that only ends, and the kept folder of the process it proves the
/// walls with, which is no project's id.
pub const PROVEN: &str = "proven";

/// The internal URL of each unit a project's process reaches, which is all its network is: a Unix
/// socket for each, whose connections the main process carries there.
pub struct Units {
    pub conductor: String,
    pub egress: String,
}

/// Where project processes live: each project's kept folder in `compiled`, each process's home in
/// `homes`; the program each runs, and what it reads beside its own folders; and the settings each
/// one reads, the only ones it is passed.
pub struct Lodging {
    pub compiled: PathBuf,
    pub homes: PathBuf,
    pub program: PathBuf,
    pub read: Vec<PathBuf>,
    pub units: Units,
    pub settings: Vec<(String, String)>,
}

/// The home of a project process and the folder of its sockets, removed when this is dropped: once
/// it ended, or if it did not start.
struct Folders {
    home: PathBuf,
    sockets: PathBuf,
}

impl Drop for Folders {
    fn drop(&mut self) {
        // A folder that cannot be removed now goes with every other at the next start.
        for folder in [&self.home, &self.sockets] {
            let _removed = std::fs::remove_dir_all(folder);
        }
    }
}

/// A project process that was started, as its warden, which ends when it does; what carries the
/// connections of its sockets; and its folders.
struct Started {
    child: Child,
    _carriers: [Carrier; 2],
    #[cfg_attr(not(test), expect(dead_code, reason = "dropping it removes them"))]
    folders: Folders,
}

pub struct Processes {
    /// The binary that raises the walls around each project process.
    warden: PathBuf,
    /// The main key, of which each project process gets only its project's.
    key: Key,
    /// `sandbox`'s key to `conductor`, of which each project process gets only its project's.
    root: ConductorRoot,
    lodging: Lodging,
    /// The uid and gid of each project process and of each warden to start, each given once.
    users: Box<dyn Iterator<Item = (u32, u32)> + Send + Sync>,
    children: BTreeMap<String, Started>,
    /// What each project's walls refused and no one took yet.
    refused: Arc<Mutex<BTreeMap<String, Tally>>>,
}

impl Processes {
    pub fn new(
        warden: PathBuf,
        (key, root): (Key, ConductorRoot),
        lodging: Lodging,
        users: impl Iterator<Item = (u32, u32)> + Send + Sync + 'static,
    ) -> Self {
        Self {
            warden,
            key,
            root,
            lodging,
            users: Box::new(users),
            children: BTreeMap::new(),
            refused: Arc::default(),
        }
    }

    /// The next user, which no process had.
    fn user(&mut self) -> io::Result<(u32, u32)> {
        self.users
            .next()
            .ok_or_else(|| io::Error::other("no user is left"))
    }

    /// Starts a process of `project` running `program` with `arguments`, behind walls of its own,
    /// with its folders made its user's and its sockets carried: what was started, and the ends of
    /// its warden's standard input and output.
    fn spawned(
        &mut self,
        (project, program): (&str, PathBuf),
        arguments: Vec<String>,
    ) -> io::Result<(Started, ChildStdin, ChildStdout)> {
        let user = self.user()?;
        let folders = Folders {
            home: self.lodging.homes.join(user.0.to_string()),
            sockets: self.lodging.homes.join(format!("{}-out", user.0)),
        };
        let mut read = self.lodging.read.clone();
        read.push(folders.sockets.clone());
        let plan = Plan {
            program,
            arguments,
            user,
            warden: self.user()?,
            read,
            kept: self.lodging.compiled.join(project),
            home: folders.home.clone(),
        };
        own(&plan.kept, user)?;
        own(&plan.home, user)?;
        let carriers = self.carriers(&folders.sockets)?;
        let mut child = self.warden_of(&plan, &folders.sockets)?.spawn()?;
        let missing = || io::Error::other("its standard input or output is missing");
        let input = child.stdin.take().ok_or_else(missing)?;
        let output = child.stdout.take().ok_or_else(missing)?;
        let started = Started {
            child,
            _carriers: carriers,
            folders,
        };
        Ok((started, input, output))
    }

    /// Makes the folder `sockets` with a socket to each unit, and what carries its connections there.
    fn carriers(&self, sockets: &Path) -> io::Result<[Carrier; 2]> {
        // A folder an earlier process of the same name left would hold sockets nothing answers.
        let _left = std::fs::remove_dir_all(sockets);
        DirBuilder::new().mode(REACHED).create(sockets)?;
        let at_once = Arc::new(Semaphore::new(CONNECTIONS_MAX));
        let carried = |name: &str, unit: &str| {
            let path = sockets.join(name);
            let socket = UnixListener::bind(&path)?;
            std::fs::set_permissions(&path, Permissions::from_mode(ANSWERS))?;
            Carrier::start(socket, unit, Arc::clone(&at_once)).map_err(io::Error::other)
        };
        let Units { conductor, egress } = &self.lodging.units;
        Ok([
            carried(TO_CONDUCTOR, conductor)?,
            carried(TO_EGRESS, egress)?,
        ])
    }

    /// The command of the warden of `plan`: root until its walls stand, with the environment the
    /// project's process gets, which it passes on.
    fn warden_of(&self, plan: &Plan, sockets: &Path) -> io::Result<Command> {
        let mut command = Command::new(&self.warden);
        command
            .arg(WARDEN)
            .arg(serde_json::to_string(plan)?)
            .env_clear()
            .envs(
                self.lodging
                    .settings
                    .iter()
                    .map(|(name, value)| (name, value)),
            )
            .env(CONDUCTOR_SOCKET, sockets.join(TO_CONDUCTOR))
            .env(EGRESS_SOCKET, sockets.join(TO_EGRESS))
            .env("HOME", &plan.home)
            .env("TMPDIR", &plan.home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        Ok(command)
    }

    /// Starts `project`'s process and writes its keys to its warden, which hands them on once the
    /// walls stand.
    async fn started(&mut self, project: &str) -> io::Result<Started> {
        let arguments = vec!["project".to_owned(), project.to_owned()];
        let program = self.lodging.program.clone();
        let (started, mut input, output) = self.spawned((project, program), arguments)?;
        tokio::spawn(heard(project.to_owned(), output, Arc::clone(&self.refused)));
        let keys = ProjectKeys {
            kept: self.key.of_project(project),
            conductor: self.root.of_project(project),
        };
        input.write_all(&keys.bytes()).await?;
        Ok(started)
    }

    /// Raises every wall once, around a process of this binary that only ends, so `sandbox` starts
    /// nothing if one cannot be raised: the warden says which on the standard error.
    pub async fn proven(&mut self) -> io::Result<()> {
        let nothing = (PROVEN, self.warden.clone());
        let (mut started, input, _output) = self.spawned(nothing, vec![PROVEN.to_owned()])?;
        drop(input);
        let ended = started.child.wait().await?;
        drop(started);
        std::fs::remove_dir_all(self.lodging.compiled.join(PROVEN))?;
        if ended.success() {
            Ok(())
        } else {
            Err(io::Error::other(
                "a wall around a project's process could not be raised",
            ))
        }
    }
}

/// Adds to `refused` every refusal a warden of `project` tells in `output`, until it ends.
async fn heard(project: String, output: ChildStdout, refused: Arc<Mutex<BTreeMap<String, Tally>>>) {
    let mut lines = BufReader::new(output).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let mut refused = whole(&refused);
        refused.entry(project.clone()).or_default().read(&line);
    }
}

/// What was refused, whole whatever its last holder met.
fn whole(refused: &Mutex<BTreeMap<String, Tally>>) -> MutexGuard<'_, BTreeMap<String, Tally>> {
    refused.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives the folder at `path` to the uid and gid `user`, with mode 0700, made when it is missing:
/// only the folder, never what it holds, so no file a process left in it is given away, and never
/// a link.
fn own(path: &Path, (uid, gid): (u32, u32)) -> io::Result<()> {
    match DirBuilder::new().mode(OWN).create(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if !std::fs::symlink_metadata(path)?.is_dir() {
                return Err(io::Error::other("it is not a folder"));
            }
        }
        made => made?,
    }
    lchown(path, Some(uid), Some(gid))?;
    std::fs::set_permissions(path, Permissions::from_mode(OWN))
}

impl Workers for Processes {
    fn running(&mut self) -> BTreeSet<String> {
        // A process that exited, or whose state cannot be read, is forgotten, so its project can
        // be started again, and its home goes with it.
        self.children
            .retain(|_, started| matches!(started.child.try_wait(), Ok(None)));
        self.children.keys().cloned().collect()
    }

    /// A process whose keys cannot be written reads fewer than its keys and exits on its own, since
    /// the main process, without `KILL`, cannot signal another user's process.
    async fn start(&mut self, project: &str) -> Result<(), PortError> {
        let started = self.started(project).await.map_err(|error| {
            PortError(format!("the process of {project} did not start: {error}"))
        })?;
        self.children.insert(project.to_owned(), started);
        Ok(())
    }

    fn refused(&mut self) -> BTreeMap<String, Tally> {
        std::mem::take(&mut *whole(&self.refused))
    }

    fn keep(&mut self, project: String, refused: Tally) {
        let mut waiting = whole(&self.refused);
        let kept = waiting.entry(project).or_default();
        for (tried, count) in refused {
            kept.add(tried, count);
        }
    }
}

#[cfg(test)]
mod tests;
