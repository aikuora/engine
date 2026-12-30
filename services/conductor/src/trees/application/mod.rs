//! Trees' use cases: showing the tree of an approval once, as its first version, and reading the
//! version that answers it; checking a screen a model shows, keeping it, and reading it again.

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId};

use super::domain::screen::{Component, Refused, Screen, read};
use super::domain::{FIRST_VERSION, InterfaceTree, Node, Shown, effect_tree};
use super::ports::{DataCheck, KeptScreen, ShownFor, TreeStore};

/// Builds the tree `shown` says for `approval`, and keeps it as its first version, as part of
/// `work`: the tree as shown, in `session` when a session shows it.
pub async fn show_tree(
    store: &impl TreeStore,
    work: &mut Work,
    (project, approval, session): (&ProjectId, &ApprovalId, Option<&AgentSessionId>),
    shown: Shown,
) -> Result<InterfaceTree, StoreError> {
    let root = effect_tree(shown);
    let shown_in = (project, ShownFor::One(approval), session);
    store.keep(work, shown_in, (FIRST_VERSION, &root)).await
}

/// Keeps `root`, a list's tree, as the first version shown for the list `list`, as `show_tree` does.
pub async fn show_list(
    store: &impl TreeStore,
    work: &mut Work,
    (project, list, session): (&ProjectId, &ApprovalId, Option<&AgentSessionId>),
    root: &Node,
) -> Result<InterfaceTree, StoreError> {
    let shown_in = (project, ShownFor::List(list), session);
    store.keep(work, shown_in, (FIRST_VERSION, root)).await
}

/// The newest tree shown for `approval`, or for the list of that id, the only one whose version answers it, read as part of
/// `work`.
pub async fn newest_tree(
    store: &impl TreeStore,
    work: &mut Work,
    approval: &ApprovalId,
) -> Result<Option<InterfaceTree>, StoreError> {
    store.newest(work, approval).await
}

/// The screen `input` says, showing only `components`. It is read apart from what serves everyone
/// else, since what a builder and a model wrote decides how long it takes, within its limits.
pub async fn check_screen(
    check: impl DataCheck,
    components: Vec<Component>,
    input: Value,
) -> Result<Screen, Refused> {
    tokio::task::spawn_blocking(move || {
        read(&input, &components, &|component, data| {
            check.fits(component, data)
        })
    })
    .await
    .unwrap_or_else(|_| Err(Refused::new("", "it could not be read")))
}

/// Keeps `screen` as the tree the step `step` of `session` showed, as part of `work`.
pub async fn keep_screen(
    store: &impl TreeStore,
    work: &mut Work,
    shown_in: (&ProjectId, &AgentSessionId, &str),
    screen: &KeptScreen,
) -> Result<(), StoreError> {
    store.keep_screen(work, shown_in, screen).await
}

/// Each kept screen whose tree `ids` names, read as part of `work`; with a null message unless
/// `whole`, for what reads only its text.
pub async fn screens(
    store: &impl TreeStore,
    work: &mut Work,
    ids: &[String],
    whole: bool,
) -> Result<Vec<KeptScreen>, StoreError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    store.screens(work, ids, whole).await
}
