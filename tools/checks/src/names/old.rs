//! The modules written before the check, which it does not judge.

/// Each unit's old modules. A module leaves the list when it is moved to the form the check asks
/// for, and none ever enters it.
const OLD: [(&str, &[&str]); 4] = [
    (
        "conductor",
        &[
            "agents",
            "callers",
            "credentials",
            "deploys",
            "events",
            "governance",
            "identity",
            "metering",
            "record",
            "runs",
            "tenancy",
            "trees",
        ],
    ),
    ("egress", &["calls", "models", "oidc"]),
    ("sandbox", &["builds", "runs", "supervisor", "walls"]),
    ("vault", &["callers", "credentials", "keys"]),
];

pub fn is_old(unit: &str, module: &str) -> bool {
    OLD.iter()
        .any(|(name, modules)| *name == unit && modules.contains(&module))
}
