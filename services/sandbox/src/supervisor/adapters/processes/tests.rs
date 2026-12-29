//! Project processes as a stand-in of the warden each is started through sees them: each in a process of its
//! own, with its kept folder and its home its user's alone, only the settings it reads, and its keys only
//! on its standard input.

use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use super::*;
use crate::keys::KEY_BYTES;
use crate::supervisor::users;

const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
/// A setting a project process reads, which it is passed.
const PASSED: (&str, &str) = ("AIKUORA_SANDBOX_POLL_MILLIS", "250");

/// The program a project process runs behind its walls.
const PROGRAM: &str = "/usr/local/bin/sandbox";

fn main_key() -> Key {
    Key::read(&[3; KEY_BYTES][..]).unwrap()
}

fn root() -> ConductorRoot {
    ConductorRoot::new("sandbox-work-key").unwrap()
}

/// A folder of this test alone, made empty.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("aik-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("compiled")).unwrap();
    std::fs::create_dir_all(folder.join("homes")).unwrap();
    folder
}

/// The tests' own uid, or gid with `-g`.
fn own(flag: &str) -> u32 {
    let output = std::process::Command::new("id").arg(flag).output().unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn me() -> u32 {
    own("-u")
}

/// Users of their own when the tests run as root, which alone may give them; the tests' own user
/// and group for every process when not.
fn test_users() -> Box<dyn Iterator<Item = (u32, u32)> + Send + Sync> {
    if me() == 0 {
        Box::new(users())
    } else {
        Box::new(std::iter::repeat((me(), own("-g"))))
    }
}

/// Project processes running `program`, lodged in `folder`.
fn processes(program: PathBuf, folder: &Path) -> Processes {
    let lodging = Lodging {
        compiled: folder.join("compiled"),
        homes: folder.join("homes"),
        program: PathBuf::from(PROGRAM),
        read: vec![PathBuf::from("/opt/compiler")],
        units: Units {
            conductor: "https://conductor:8081".to_owned(),
            egress: "https://egress:8080".to_owned(),
        },
        settings: vec![(PASSED.0.to_owned(), PASSED.1.to_owned())],
    };
    Processes::new(program, (main_key(), root()), lodging, test_users())
}

/// A shell script running `script`, standing in for `sandbox warden <plan>`: `$1` is
/// `warden` and `$2` the plan. One that ends reads its input first, as a warden does, or the keys
/// could find no one to take them.
fn stand_in(name: &str, script: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("aikuora-supervisor-test-{name}.sh"));
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    path
}

/// Waits for `project`'s process to exit.
async fn exited(processes: &mut Processes, project: &str) {
    let started = processes.children.get_mut(project).unwrap();
    started.child.wait().await.unwrap();
}

/// What a project process wrote into its home as `name`.
fn received(home: &Path, name: &str) -> Vec<u8> {
    std::fs::read(home.join(name)).unwrap()
}

/// The owner and mode of `path`.
fn owner_and_mode(path: &Path) -> (u32, u32) {
    let metadata = std::fs::symlink_metadata(path).unwrap();
    (metadata.uid(), metadata.permissions().mode() & 0o777)
}

#[tokio::test]
async fn each_project_runs_in_a_process_of_its_own() {
    let folder = folder("own");
    let mut processes = processes(stand_in("sleep", "sleep 30"), &folder);
    processes.start(FIRST).await.unwrap();
    processes.start(SECOND).await.unwrap();
    let ids: Vec<Option<u32>> = processes
        .children
        .values()
        .map(|started| started.child.id())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1], "two projects share a process");
    assert_eq!(
        processes.running(),
        BTreeSet::from([FIRST.to_owned(), SECOND.to_owned()])
    );
}

#[tokio::test]
async fn a_process_that_exited_is_forgotten_with_its_home() {
    let folder = folder("exit");
    let mut processes = processes(stand_in("exit", "cat > /dev/null"), &folder);
    processes.start(FIRST).await.unwrap();
    let home = processes.children[FIRST].folders.home.clone();
    assert!(home.is_dir());
    exited(&mut processes, FIRST).await;
    assert_eq!(processes.running(), BTreeSet::new());
    assert!(!home.exists());
    assert_eq!(std::fs::read_dir(folder.join("homes")).unwrap().count(), 0);
}

/// The plan the warden of the process at home in `home` was started with, as the stand-in wrote
/// its arguments.
fn plan(home: &Path) -> Plan {
    let arguments = String::from_utf8(received(home, "arguments")).unwrap();
    let plan = arguments.trim_end().strip_prefix("warden ").unwrap();
    serde_json::from_str(plan).unwrap()
}

#[tokio::test]
async fn a_warden_is_told_its_project_s_program_its_user_and_the_folders_only_that_user_has() {
    let folder = folder("user");
    let mut processes = processes(
        stand_in("user", "cat > /dev/null; echo \"$*\" > \"$HOME/arguments\""),
        &folder,
    );
    let kept = folder.join("compiled").join(FIRST);
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::set_permissions(&kept, Permissions::from_mode(0o777)).unwrap();
    std::fs::write(kept.join("left"), "a file an earlier process kept").unwrap();
    let mut plans = Vec::new();
    for project in [FIRST, SECOND] {
        processes.start(project).await.unwrap();
        exited(&mut processes, project).await;
        let home = processes.children[project].folders.home.clone();
        let plan = plan(&home);
        assert_eq!(plan.program, Path::new(PROGRAM));
        assert_eq!(plan.arguments, ["project", project]);
        let sockets = folder.join("homes").join(format!("{}-out", plan.user.0));
        assert_eq!(plan.read, [Path::new("/opt/compiler"), &sockets]);
        assert_eq!(plan.kept, folder.join("compiled").join(project));
        assert_eq!(plan.home, home);
        assert_eq!(owner_and_mode(&plan.home), (plan.user.0, 0o700));
        assert_eq!(owner_and_mode(&plan.kept), (plan.user.0, 0o700));
        plans.push(plan);
    }
    assert_eq!(
        owner_and_mode(&kept.join("left")).0,
        me(),
        "nothing in the folder is given away"
    );
    if me() == 0 {
        let given = plans.iter().flat_map(|plan| [plan.user.0, plan.warden.0]);
        let users: BTreeSet<u32> = given.collect();
        assert_eq!(users.len(), 4, "two processes share a user");
        assert!(users.iter().all(|user| *user >= 100_000));
    }
}

#[tokio::test]
async fn what_a_warden_says_was_refused_is_added_up_by_project_until_it_is_taken() {
    let folder = folder("refused");
    let script = "cat > /dev/null; echo 'connection.tcp_ipv4 2'; echo 'connection.tcp_ipv4 1'";
    let mut processes = processes(stand_in("refused", script), &folder);
    processes.start(FIRST).await.unwrap();
    let mut refused = processes.refused();
    while refused
        .get(FIRST)
        .is_none_or(|tally| tally.lines() != "connection.tcp_ipv4 3\n")
    {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        for (project, tally) in std::mem::take(&mut refused) {
            processes.keep(project, tally);
        }
        refused = processes.refused();
    }
    assert_eq!(processes.refused(), BTreeMap::new());
}

#[tokio::test]
async fn walls_that_do_not_stand_are_told_and_leave_nothing_behind() {
    for (script, stand) in [("exit 0", true), ("exit 1", false)] {
        let folder = folder("proven");
        let mut processes = processes(stand_in("proven", script), &folder);
        assert_eq!(processes.proven().await.is_ok(), stand, "{script}");
        assert_eq!(processes.running(), BTreeSet::new());
        for left in ["homes", "compiled"] {
            assert_eq!(std::fs::read_dir(folder.join(left)).unwrap().count(), 0);
        }
    }
}

#[tokio::test]
async fn a_kept_folder_that_is_a_link_starts_no_process() {
    let folder = folder("link");
    let mut processes = processes(stand_in("link", "exit 0"), &folder);
    let elsewhere = folder.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, folder.join("compiled").join(FIRST)).unwrap();
    let before = owner_and_mode(&elsewhere);
    assert!(processes.start(FIRST).await.is_err());
    assert_eq!(owner_and_mode(&elsewhere), before);
    assert_eq!(std::fs::read_dir(folder.join("homes")).unwrap().count(), 0);
}

#[tokio::test]
async fn a_process_that_does_not_start_leaves_no_folder_but_its_kept_one() {
    let folder = folder("absent");
    let mut processes = processes(folder.join("no-warden"), &folder);
    assert!(processes.start(FIRST).await.is_err());
    assert_eq!(std::fs::read_dir(folder.join("homes")).unwrap().count(), 0);
}

#[tokio::test]
async fn the_keys_reach_a_project_process_only_on_its_standard_input() {
    let folder = folder("key");
    let script =
        "cat > \"$HOME/input\"; echo \"$*\" > \"$HOME/arguments\"; env > \"$HOME/environment\"";
    let mut processes = processes(stand_in("key", script), &folder);
    processes.start(FIRST).await.unwrap();
    exited(&mut processes, FIRST).await;
    let home = processes.children[FIRST].folders.home.clone();
    let (kept, conductor) = (main_key().of_project(FIRST), root().of_project(FIRST));
    let mut input = kept.bytes().to_vec();
    input.extend_from_slice(conductor.bytes());
    assert_eq!(received(&home, "input"), input);
    let environment = received(&home, "environment");
    let mut shown = String::from_utf8_lossy(&environment).into_owned();
    shown.push_str(&String::from_utf8(received(&home, "arguments")).unwrap());
    for key in [&kept, &conductor] {
        let hex = crate::digest::hex(key.bytes());
        assert!(
            !environment
                .windows(KEY_BYTES)
                .any(|bytes| bytes == key.bytes())
        );
        assert!(!shown.contains(&hex) && !shown.contains(&key.bearer()));
    }
    assert!(!shown.contains("sandbox-work-key"));
    // The shell adds its own working folder and level; nothing else is the main process's.
    let mut names: Vec<&str> = shown
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name))
        .filter(|name| !["PWD", "OLDPWD", "SHLVL", "_"].contains(name))
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [CONDUCTOR_SOCKET, EGRESS_SOCKET, PASSED.0, "HOME", "TMPDIR"]
    );
    assert!(shown.contains(&format!("{}={}", PASSED.0, PASSED.1)));
}
