//! What trees need from outside: where the trees shown for each approval and in each session are
//! kept, and whether a component's data is what its schema takes.

use std::future::Future;

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId};

use super::domain::screen::Component;
use super::domain::{InterfaceTree, Node};

/// A screen as it is kept: its tree's id and version, its A2UI message and its text form.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptScreen {
    pub id: String,
    pub version: u32,
    pub message: Value,
    pub text: String,
}

/// The check of a component's data against the schema the builder declared.
pub trait DataCheck: Send + 'static {
    /// Why `data` is not what `component` takes, naming the field and the rule, never the value.
    fn fits(&self, component: &Component, data: &Value) -> Result<(), String>;
}

/// What a tree is shown for: one approval, or a list of them, by the list's id.
#[derive(Debug, Clone, Copy)]
pub enum ShownFor<'a> {
    One(&'a ApprovalId),
    List(&'a ApprovalId),
}

pub trait TreeStore: Sync {
    /// Keeps, as part of `work`, `root` as the version `version` of the tree shown for an approval
    /// or a list, in `session` when a session shows it: the tree as kept, with its id.
    fn keep(
        &self,
        work: &mut Work,
        shown_in: (&ProjectId, ShownFor<'_>, Option<&AgentSessionId>),
        tree: (u32, &Node),
    ) -> impl Future<Output = Result<InterfaceTree, StoreError>> + Send;

    /// The newest version of the tree shown for `approval`, or for the list of that id, read as part of `work`.
    fn newest(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> impl Future<Output = Result<Option<InterfaceTree>, StoreError>> + Send;

    /// Keeps, as part of `work`, the screen the step `step` of `session` showed.
    fn keep_screen(
        &self,
        work: &mut Work,
        shown_in: (&ProjectId, &AgentSessionId, &str),
        screen: &KeptScreen,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Each kept screen whose tree `ids` names, in no order, read as part of `work`; with a null
    /// message unless `whole`.
    fn screens(
        &self,
        work: &mut Work,
        ids: &[String],
        whole: bool,
    ) -> impl Future<Output = Result<Vec<KeptScreen>, StoreError>> + Send;
}
