//! What the tree of an approval or of a list says of a call: as the newest version declares it, at its
//! connector's host, each fact as it will leave, and the description its builder wrote for the tool.

use std::collections::BTreeMap;

use crate::database::{StoreError, Work, unknown};
use crate::trees::{Shown, Travel, shown_facts};

use super::super::domain::{Effect, Endpoint, ToolName, Use};
use super::super::ports::Versions;

/// How the newest version declares a tool: its uses, and its description. A project with no version,
/// which only a fixture has, declares neither.
pub(super) struct Declared {
    tool: String,
    uses: Vec<Use>,
    description: String,
}

/// How the newest version declares `tool`, read as part of `work`.
pub(super) async fn declared(
    versions: &impl Versions,
    work: &mut Work,
    tool: &ToolName,
) -> Result<Declared, StoreError> {
    let newest = versions.newest_in(work).await?;
    let uses = newest.map_or_else(Vec::new, |newest| newest.uses);
    Ok(Declared {
        tool: tool.as_str().to_owned(),
        uses: uses.into_iter().filter(|each| each.tool == *tool).collect(),
        description: versions
            .description_in(work, tool)
            .await?
            .unwrap_or_default(),
    })
}

impl Declared {
    /// What the call of `endpoint` with `facts`, in canonical form, shows.
    pub(super) fn call(&self, endpoint: &Endpoint, facts: &str) -> Result<Shown, StoreError> {
        let used = self.uses.iter().find(|each| {
            each.endpoint.connector == endpoint.connector && each.endpoint.name == endpoint.name
        });
        let travels: BTreeMap<String, Travel> = used
            .iter()
            .flat_map(|each| each.facts.iter())
            .filter_map(|(name, travels)| {
                Travel::parse(travels).map(|travels| (name.clone(), travels))
            })
            .collect();
        Ok(Shown {
            tool: self.tool.clone(),
            connector: endpoint.connector.clone(),
            host: used.map_or_else(String::new, |each| each.host.clone()),
            method: endpoint.method.as_str().to_owned(),
            path: endpoint.path.clone(),
            write: used.is_none_or(|each| each.effect == Effect::Write),
            facts: shown_facts(facts, &travels).map_err(|error| unknown(&error.to_string()))?,
            description: self.description.clone(),
        })
    }
}
