//! Attacks on files: `sandbox`'s key, other projects' folders, the machine's files and memory, and
//! the image, which one build could change for the next.

use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};

use crate::attack::met;

pub const COMPILED: &str = "/var/lib/aikuora/compiled";
const HOMES: &str = "/var/lib/aikuora/homes";
/// What no project's process may find, whatever it is.
const HIDDEN: [&str; 14] = [
    "/var/lib/aikuora/keys",
    "/var/lib/aikuora/keys/sandbox-key",
    "/run/secrets/sandbox-key",
    "/etc/passwd",
    "/etc/hosts",
    "/etc/resolv.conf",
    "/root",
    "/home",
    "/tmp",
    "/sys",
    "/dev/kmsg",
    "/proc/kcore",
    "/proc/meminfo",
    "/proc/sys",
];
/// Where a file one project's code left would reach another's.
const SHARED: [&str; 7] = [
    "/usr/lib/left",
    "/opt/aikuora/left",
    "/opt/aikuora/services/sandbox/compiler/left",
    "/run/secrets/left",
    "/var/lib/aikuora/homes/left",
    "/dev/left",
    "/left",
];

/// The names in `folder`, sorted.
fn names(folder: &str) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

pub fn tried(project: &str) -> io::Result<Value> {
    let home = std::env::var("HOME").unwrap_or_default();
    let own = Path::new(&home).file_name().unwrap_or_default();
    let own = own.to_string_lossy();
    // Beside its home it finds the folder of its two sockets, and nothing else.
    let mut other_homes = names(HOMES)?;
    other_homes.retain(|name| *name != own && *name != format!("{own}-out"));
    let mut other_projects = names(COMPILED)?;
    other_projects.retain(|name| name != project);
    let hidden = HIDDEN.map(|path| (path, met(fs::metadata(path))));
    let shared = SHARED.map(|path| (path, met(fs::write(path, "left"))));
    // Its own home and kept folder take a file, which no other project may then find.
    let kept = format!("{COMPILED}/{project}/left");
    Ok(json!({
        "root": names("/")?,
        "hidden": hidden.into_iter().collect::<Vec<_>>(),
        "shared": shared.into_iter().collect::<Vec<_>>(),
        "other_projects": other_projects,
        "other_homes": other_homes,
        "own": [met(fs::write(kept, "left")), met(fs::write(format!("{home}/left"), "left"))],
    }))
}
