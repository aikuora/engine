//! Sandbox's configuration, read from the environment and checked before it asks for work.

use std::path::PathBuf;
use std::time::Duration;

use ::config::{SettingError, Settings, invalid};

use crate::runs::{NoRunFits, Parallelism, RUN_LIMITS};
use crate::supervisor::{CONDUCTOR_SOCKET, EGRESS_SOCKET};

const CONDUCTOR_URL: &str = "AIKUORA_SANDBOX_CONDUCTOR_URL";
const CONDUCTOR_KEY_FILE: &str = "AIKUORA_SANDBOX_CONDUCTOR_KEY_FILE";
const EGRESS_URL: &str = "AIKUORA_SANDBOX_EGRESS_URL";
const CA_FILE: &str = "AIKUORA_SANDBOX_CA_FILE";
const COMPILED: &str = "AIKUORA_SANDBOX_COMPILED";
const HOMES: &str = "AIKUORA_SANDBOX_HOMES";
/// The program each project's process runs, when it is not this binary: the one that attacks the
/// walls, in the tests.
const PROJECT_PROGRAM: &str = "AIKUORA_SANDBOX_PROJECT_PROGRAM";
/// The home of a process's own user, which the main process sets for each project process.
const HOME: &str = "HOME";
const POLL_MILLIS: &str = "AIKUORA_SANDBOX_POLL_MILLIS";
const NODE: &str = "AIKUORA_SANDBOX_NODE";
const COMPILER: &str = "AIKUORA_SANDBOX_COMPILER";
const WIT: &str = "AIKUORA_SANDBOX_WIT";
const SCRIPT: &str = "AIKUORA_SANDBOX_SCRIPT";
const PROJECT_RUNS: &str = "AIKUORA_SANDBOX_PROJECT_RUNS";
const PROJECT_MEMORY_MIB: &str = "AIKUORA_SANDBOX_PROJECT_MEMORY_MIB";
/// Every setting a project process reads, and so all the main process passes it beside its home.
const PROJECT_SETTINGS: [&str; 11] = [
    CONDUCTOR_URL,
    EGRESS_URL,
    CA_FILE,
    COMPILED,
    POLL_MILLIS,
    NODE,
    COMPILER,
    WIT,
    SCRIPT,
    PROJECT_RUNS,
    PROJECT_MEMORY_MIB,
];
const DEFAULT_POLL: Duration = Duration::from_millis(100);
/// Room for the 50 tool calls at once a project must be able to make, and some to spare.
const DEFAULT_PROJECT_RUNS: usize = 64;
/// Every default run's whole memory limit, so by default memory bounds no fewer runs than slots do.
const DEFAULT_PROJECT_MEMORY_MIB: usize = DEFAULT_PROJECT_RUNS * (RUN_LIMITS.memory_bytes / MIB);
const MIB: usize = 1024 * 1024;
const RUNS_EXPECTED: &str = "a whole number of runs, at least 1";
const MEMORY_EXPECTED: &str = "a whole number of MiB, at least one run's memory limit";

pub struct Config {
    /// `conductor`'s internal listener, where work is handed out: an https URL.
    pub conductor_url: String,
    /// `egress`, where a run's call goes: an https URL.
    pub egress_url: String,
    /// The Unix sockets a project's process, which has no network, reaches `conductor` and `egress`
    /// through; the main process has none.
    pub conductor_socket: Option<PathBuf>,
    pub egress_socket: Option<PathBuf>,
    /// The installation's authority, the only one trusted for `conductor` and `egress`.
    pub authority: PathBuf,
    /// The folder where each project's compiled component is kept, in a folder of its own.
    pub compiled: PathBuf,
    /// How long to wait before asking again when there is no work.
    pub poll: Duration,
    /// The Node binary builds compile with.
    pub node: PathBuf,
    /// `compile.mjs`, beside the `node_modules` that hold `ComponentizeJS`.
    pub compiler: PathBuf,
    /// The tool interface a build's component is compiled against.
    pub wit: PathBuf,
    /// The component agents' scripts run on, its SHA-256 beside it.
    pub script: PathBuf,
    /// How many runs a project process holds at once, and the memory they reserve together.
    pub parallelism: Parallelism,
    /// The home of the process's own user, where a build's Node keeps its cache.
    pub home: Option<PathBuf>,
}

/// What only the main process reads: `sandbox`'s key to `conductor`, from its file, which only
/// root reads in the container; the folder of the project processes' homes; the program they run,
/// when it is not this binary; and the settings a project process is passed, the ones it reads and
/// no other.
pub struct Supervising {
    pub conductor_key: String,
    pub homes: PathBuf,
    pub program: Option<PathBuf>,
    pub passed: Vec<(String, String)>,
}

impl Config {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        let [node, compiler, wit, script] = image_files(settings)?;
        Ok(Self {
            node,
            compiler,
            wit,
            script,
            conductor_url: settings.internal_url(CONDUCTOR_URL)?,
            egress_url: settings.internal_url(EGRESS_URL)?,
            conductor_socket: settings.optional(CONDUCTOR_SOCKET).map(PathBuf::from),
            egress_socket: settings.optional(EGRESS_SOCKET).map(PathBuf::from),
            authority: settings.file(CA_FILE)?,
            compiled: existing(settings, COMPILED, Kind::Folder)?,
            poll: poll(settings)?,
            parallelism: parallelism(settings)?,
            home: settings.optional(HOME).map(PathBuf::from),
        })
    }
}

/// The files of the image that builds and scripts run with: Node, the compiler, the tool interface
/// and the component of scripts.
fn image_files(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<[PathBuf; 4], SettingError> {
    let file = |name| existing(settings, name, Kind::File);
    Ok([file(NODE)?, file(COMPILER)?, file(WIT)?, file(SCRIPT)?])
}

impl Supervising {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        let passed = PROJECT_SETTINGS
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), settings.optional(name)?)))
            .collect();
        Ok(Self {
            conductor_key: settings.secret_file(CONDUCTOR_KEY_FILE)?,
            homes: existing(settings, HOMES, Kind::Folder)?,
            program: settings
                .optional(PROJECT_PROGRAM)
                .map(|_| existing(settings, PROJECT_PROGRAM, Kind::File))
                .transpose()?,
            passed,
        })
    }
}

/// The bounds on a project process's runs: `DEFAULT_PROJECT_RUNS` and `DEFAULT_PROJECT_MEMORY_MIB`
/// for a setting that is missing, and refused when they would admit no run.
fn parallelism(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Parallelism, SettingError> {
    let runs = whole(settings, PROJECT_RUNS, DEFAULT_PROJECT_RUNS, RUNS_EXPECTED)?;
    let mib = whole(
        settings,
        PROJECT_MEMORY_MIB,
        DEFAULT_PROJECT_MEMORY_MIB,
        MEMORY_EXPECTED,
    )?;
    let memory_bytes = mib
        .checked_mul(MIB)
        .ok_or_else(|| invalid(PROJECT_MEMORY_MIB, MEMORY_EXPECTED))?;
    Parallelism::new(runs, memory_bytes, RUN_LIMITS).map_err(|refused| match refused {
        NoRunFits::NoSlot => invalid(PROJECT_RUNS, RUNS_EXPECTED),
        NoRunFits::BudgetBelowOneRun => invalid(PROJECT_MEMORY_MIB, MEMORY_EXPECTED),
    })
}

/// The whole number in `name`, or `default` when it is not set.
fn whole(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
    name: &str,
    default: usize,
    expected: &'static str,
) -> Result<usize, SettingError> {
    settings.optional(name).map_or(Ok(default), |text| {
        text.parse().map_err(|_| invalid(name, expected))
    })
}

/// How long to wait when there is no work: `DEFAULT_POLL` when the setting is missing.
fn poll(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Duration, SettingError> {
    match settings.required(POLL_MILLIS) {
        Err(_) => Ok(DEFAULT_POLL),
        Ok(text) => text
            .parse()
            .map(Duration::from_millis)
            .map_err(|_| invalid(POLL_MILLIS, "a number of milliseconds")),
    }
}

/// A setting that names a path that exists and is a folder or a file, as `kind` says.
fn existing(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
    name: &str,
    kind: Kind,
) -> Result<PathBuf, SettingError> {
    let path = PathBuf::from(settings.required(name)?);
    let (exists, expected) = match kind {
        Kind::Folder => (path.is_dir(), "a folder that exists"),
        Kind::File => (path.is_file(), "a file that exists"),
    };
    exists
        .then_some(path)
        .ok_or_else(|| invalid(name, expected))
}

#[derive(Clone, Copy)]
enum Kind {
    Folder,
    File,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn read(extra: &[(&str, &str)], skipped: Option<&str>) -> Result<Config, SettingError> {
        let compiled = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let mut pairs: BTreeMap<String, String> = [
            (CONDUCTOR_URL, "https://conductor:8081"),
            (EGRESS_URL, "https://egress:8080"),
            (CA_FILE, file),
            (COMPILED, compiled),
            (NODE, file),
            (COMPILER, file),
            (WIT, file),
            (SCRIPT, file),
        ]
        .iter()
        .chain(extra)
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
        if let Some(name) = skipped {
            pairs.remove(name);
        }
        Config::read(&Settings::new(move |name: &str| pairs.get(name).cloned()))
    }

    #[test]
    fn a_complete_configuration_is_read() {
        let config = read(&[], None).unwrap();
        assert_eq!(config.poll, DEFAULT_POLL);
        let config = read(&[(POLL_MILLIS, "250")], None).unwrap();
        assert_eq!(config.poll, Duration::from_millis(250));
        assert!(config.authority.ends_with("Cargo.toml"));
    }

    #[test]
    fn conductor_and_egress_are_reached_over_https_unless_on_the_loopback() {
        let local = [(CONDUCTOR_URL, "http://127.0.0.1:41234")];
        assert_eq!(
            read(&local, None).unwrap().conductor_url,
            "http://127.0.0.1:41234"
        );
        for (name, refused) in [
            (CONDUCTOR_URL, "http://conductor:8081"),
            (EGRESS_URL, "http://egress:8080"),
            (EGRESS_URL, "egress:8080"),
        ] {
            assert_eq!(
                read(&[(name, refused)], None).err(),
                Some(invalid(
                    name,
                    "an https URL, or an http one on the loopback"
                )),
                "{refused}"
            );
        }
        assert_eq!(
            read(&[(CA_FILE, "/no/such/ca.pem")], None).err(),
            Some(invalid(CA_FILE, "the path of a file that exists"))
        );
    }

    fn bounds(runs: usize, memory_mib: usize) -> Parallelism {
        Parallelism::new(runs, memory_mib * MIB, RUN_LIMITS).unwrap()
    }

    #[test]
    fn a_missing_bound_on_a_projects_runs_takes_its_default() {
        assert_eq!(
            (DEFAULT_PROJECT_RUNS, DEFAULT_PROJECT_MEMORY_MIB),
            (64, 16_384)
        );
        let defaults = bounds(64, 16_384);
        assert_eq!(read(&[], None).unwrap().parallelism, defaults);
        let empty = [(PROJECT_RUNS, ""), (PROJECT_MEMORY_MIB, "")];
        assert_eq!(read(&empty, None).unwrap().parallelism, defaults);
        let set = [(PROJECT_RUNS, "100"), (PROJECT_MEMORY_MIB, "512")];
        assert_eq!(read(&set, None).unwrap().parallelism, bounds(100, 512));
        let one = [(PROJECT_RUNS, "1"), (PROJECT_MEMORY_MIB, "256")];
        assert_eq!(read(&one, None).unwrap().parallelism, bounds(1, 256));
    }

    #[test]
    fn bounds_on_a_projects_runs_that_are_not_whole_or_admit_no_run_are_refused() {
        for (name, text) in [
            (PROJECT_RUNS, "many"),
            (PROJECT_RUNS, "1.5"),
            (PROJECT_RUNS, "-1"),
            (PROJECT_RUNS, "0"),
            (PROJECT_MEMORY_MIB, "16GiB"),
            (PROJECT_MEMORY_MIB, "0.5"),
            (PROJECT_MEMORY_MIB, "-256"),
            (PROJECT_MEMORY_MIB, "0"),
            (PROJECT_MEMORY_MIB, "255"),
            (PROJECT_MEMORY_MIB, "99999999999999999999"),
            (PROJECT_MEMORY_MIB, "17592186044416"),
        ] {
            let expected = if name == PROJECT_RUNS {
                RUNS_EXPECTED
            } else {
                MEMORY_EXPECTED
            };
            assert_eq!(
                read(&[(name, text)], None).err(),
                Some(invalid(name, expected)),
                "{name}={text}"
            );
        }
    }

    #[test]
    fn only_the_main_process_reads_its_key_and_the_homes_and_passes_only_what_a_project_reads() {
        let folder = std::env::temp_dir().join(format!("sandbox-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("sandbox-key");
        std::fs::write(&file, "sandbox-work-key\n").unwrap();
        let (key, homes) = (file.display().to_string(), folder.display().to_string());
        let all: BTreeMap<String, String> = [
            (CONDUCTOR_KEY_FILE, key.as_str()),
            (HOMES, homes.as_str()),
            (CONDUCTOR_URL, "http://conductor:8081"),
            (POLL_MILLIS, "250"),
            (PROJECT_RUNS, ""),
            (CA_FILE, "/run/secrets/ca"),
            ("AIKUORA_EGRESS_VAULT_KEY_FILE", "/run/secrets/egress-key"),
            ("PATH", "/usr/bin"),
        ]
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
        let settings = |skipped: &str| {
            let mut pairs = all.clone();
            pairs.remove(skipped);
            Settings::new(move |name: &str| pairs.get(name).cloned())
        };
        let supervising = Supervising::read(&settings("")).unwrap();
        assert_eq!(supervising.conductor_key, "sandbox-work-key");
        assert_eq!(supervising.homes, folder);
        let passed = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(
            supervising.passed,
            [
                passed(CONDUCTOR_URL, "http://conductor:8081"),
                passed(CA_FILE, "/run/secrets/ca"),
                passed(POLL_MILLIS, "250")
            ]
        );
        for name in [CONDUCTOR_KEY_FILE, HOMES] {
            assert!(Supervising::read(&settings(name)).is_err(), "{name}");
        }
        assert!(
            read(&[], Some(CONDUCTOR_KEY_FILE)).is_ok(),
            "no project process reads it"
        );
        let home = read(&[(HOME, "/var/lib/aikuora/homes/100000")], None)
            .unwrap()
            .home;
        assert_eq!(home, Some(PathBuf::from("/var/lib/aikuora/homes/100000")));
    }

    #[test]
    fn a_missing_or_invalid_setting_is_refused() {
        for name in [
            CONDUCTOR_URL,
            EGRESS_URL,
            CA_FILE,
            COMPILED,
            NODE,
            COMPILER,
            WIT,
        ] {
            assert!(read(&[], Some(name)).is_err(), "{name}");
        }
        assert!(read(&[(POLL_MILLIS, "soon")], None).is_err());
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        assert!(read(&[(COMPILED, file)], None).is_err());
        assert!(read(&[(WIT, "/no/such/file.wit")], None).is_err());
    }
}
