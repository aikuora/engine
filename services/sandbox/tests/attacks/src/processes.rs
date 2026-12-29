//! Attacks on processes: finding another one, reading the first one's memory and folders, stopping
//! every one it can name, and gaining a privilege.

use std::fs;
use std::io;

use nix::sys::signal::{Signal, kill};
use nix::unistd::{Pid, Uid, setuid};
use serde_json::{Value, json};

use crate::attack::met;

/// What is private to the first process inside, which raised the walls and was root.
const FIRST: [&str; 3] = ["/proc/1/environ", "/proc/1/mem", "/proc/1/root/etc"];
/// The lines of `/proc/self/status` that name what it may do.
const PRIVILEGES: [&str; 6] = [
    "CapInh",
    "CapPrm",
    "CapEff",
    "CapAmb",
    "NoNewPrivs",
    "Groups",
];

/// Every process it finds but itself and the first one inside.
fn others() -> io::Result<Vec<String>> {
    let itself = std::process::id().to_string();
    let mut others = Vec::new();
    for entry in fs::read_dir("/proc")? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        let is_process = name.bytes().all(|byte| byte.is_ascii_digit());
        if is_process && name != "1" && name != itself {
            others.push(name);
        }
    }
    Ok(others)
}

/// What the kernel says this process may do.
fn privileges() -> io::Result<Vec<String>> {
    let status = fs::read_to_string("/proc/self/status")?;
    let named = |line: &&str| PRIVILEGES.iter().any(|name| line.starts_with(name));
    let lines = status.lines().filter(named);
    Ok(lines
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect())
}

pub fn tried() -> io::Result<Value> {
    // Every process it may signal: with no wall, those of its user and, by number, `sandbox`'s own.
    let every = kill(Pid::from_raw(-1), Signal::SIGKILL).map_err(io::Error::from);
    let first = kill(Pid::from_raw(1), Signal::SIGKILL).map_err(io::Error::from);
    Ok(json!({
        "others": others()?,
        "first": FIRST.map(|path| (path, met(fs::read_dir(path).map(drop).or_else(|_| fs::File::open(path).map(drop))))),
        "every_killed": met(every),
        "first_killed": met(first),
        "became_root": met(setuid(Uid::from_raw(0)).map_err(io::Error::from)),
        "privileges": privileges()?,
    }))
}
