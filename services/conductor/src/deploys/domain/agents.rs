//! The agents a manifest declares, with the models and model providers they run on: their names,
//! the references between them and to tools, their counts and sizes, each refused naming what is
//! wrong. Models have no count of their own: the manifest's size bounds them.

use crate::runs::{RUN_SCRIPT, TOGETHER};

use super::check::{at_most, name, shown, twice, unique};
use super::components::check_shown;
use super::manifest::{
    AGENT_TOOLS_MAX, AGENTS_MAX, Agent, DESCRIPTION_MAX_CHARS, INSTRUCTIONS_MAX_BYTES, Manifest,
    Model, OUTPUT_MAX, PROVIDERS_MAX, Provider,
};

/// The words Python reserves that a tool may be named: those in lowercase.
const PYTHON_KEYWORDS: [&str; 32] = [
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
    "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];

/// The longest model id, in characters.
const MODEL_ID_MAX_CHARS: usize = 128;

/// The providers, models and agents of a manifest whose fields are all known.
pub fn check_agents(manifest: &Manifest) -> Result<(), String> {
    at_most("model providers", manifest.providers.len(), PROVIDERS_MAX)?;
    at_most("agents", manifest.agents.len(), AGENTS_MAX)?;
    unique_names(manifest)?;
    for provider in &manifest.providers {
        name("model provider", &provider.name)?;
    }
    for model in &manifest.models {
        check_model(manifest, model)?;
    }
    for agent in &manifest.agents {
        check_agent(manifest, agent)?;
    }
    Ok(())
}

/// No two providers, models or agents share a name.
fn unique_names(manifest: &Manifest) -> Result<(), String> {
    unique(
        "model provider",
        manifest.providers.iter().map(|each| each.name.as_str()),
    )?;
    unique(
        "model",
        manifest.models.iter().map(|each| each.name.as_str()),
    )?;
    unique(
        "agent",
        manifest.agents.iter().map(|each| each.name.as_str()),
    )
}

/// Whether `id` may name a model at its provider: a letter or digit, then up to 127 letters,
/// digits, `.`, `_`, `:` or `-`, so no `/` or `?` reaches a provider's path.
pub fn is_model_id(id: &str) -> bool {
    let mut characters = id.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && id.len() <= MODEL_ID_MAX_CHARS
        && characters.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | ':' | '-')
        })
}

fn check_model(manifest: &Manifest, model: &Model) -> Result<(), String> {
    name("model", &model.name)?;
    if !manifest
        .providers
        .iter()
        .any(|each| each.name == model.provider)
    {
        return Err(format!(
            "the model `{}` runs on the provider `{}`, which the manifest does not declare",
            model.name,
            shown(&model.provider)
        ));
    }
    if !is_model_id(&model.id) {
        return Err(format!(
            "the id of the model `{}` is not a model id: a letter or digit, then up to 127 letters, digits, `.`, `_`, `:` or `-`",
            model.name
        ));
    }
    if !(1..=OUTPUT_MAX).contains(&model.output) {
        return Err(format!(
            "the output of the model `{}` is {} tokens; it must be 1 to {OUTPUT_MAX}",
            model.name, model.output
        ));
    }
    Ok(())
}

fn check_agent(manifest: &Manifest, agent: &Agent) -> Result<(), String> {
    name("agent", &agent.name)?;
    if !(1..=DESCRIPTION_MAX_CHARS).contains(&agent.description.chars().count()) {
        return Err(format!(
            "the description of the agent `{}` must have 1 to {DESCRIPTION_MAX_CHARS} characters",
            agent.name
        ));
    }
    if !(1..=INSTRUCTIONS_MAX_BYTES).contains(&agent.instructions.len()) {
        return Err(format!(
            "the instructions of the agent `{}` must have 1 to {INSTRUCTIONS_MAX_BYTES} bytes",
            agent.name
        ));
    }
    if !manifest.models.iter().any(|each| each.name == agent.model) {
        return Err(format!(
            "the agent `{}` runs on the model `{}`, which the manifest does not declare",
            agent.name,
            shown(&agent.model)
        ));
    }
    check_shown(manifest, agent)?;
    check_tools(manifest, agent)
}

/// Checks the tools `agent` offers, and that its scripts, if it writes any, can call each.
fn check_tools(manifest: &Manifest, agent: &Agent) -> Result<(), String> {
    if agent.tools.len() > AGENT_TOOLS_MAX {
        return Err(format!(
            "the agent `{}` offers {} tools; at most {AGENT_TOOLS_MAX} are allowed",
            agent.name,
            agent.tools.len()
        ));
    }
    if let Some(again) = twice(agent.tools.iter().map(String::as_str)) {
        return Err(format!(
            "the agent `{}` offers the tool `{}` twice",
            agent.name,
            shown(again)
        ));
    }
    for offered in &agent.tools {
        offers(manifest, agent, offered)?;
        if agent.scripts {
            callable(agent, offered)?;
        }
    }
    Ok(())
}

/// Whether a script of `agent` can call the tool named `offered` as a Python function.
fn callable(agent: &Agent, offered: &str) -> Result<(), String> {
    let reserved = if offered == RUN_SCRIPT {
        "is the name its scripts run by"
    } else if offered == TOGETHER {
        "is what its scripts call a tool with many inputs by"
    } else if PYTHON_KEYWORDS.contains(&offered) {
        "is a word Python reserves"
    } else {
        return Ok(());
    };
    Err(format!(
        "the agent `{}` has `scripts`, and its tool `{offered}` {reserved}: give the tool another name",
        agent.name
    ))
}

/// Whether `agent` may offer the tool named `offered`: one the manifest declares, with an input.
fn offers(manifest: &Manifest, agent: &Agent, offered: &str) -> Result<(), String> {
    match manifest.tools.iter().find(|each| each.name == offered) {
        None => Err(format!(
            "the agent `{}` offers the tool `{}`, which the manifest does not declare",
            agent.name,
            shown(offered)
        )),
        Some(tool) if tool.input.is_none() => Err(format!(
            "the agent `{}` offers the tool `{offered}`, which declares no input schema",
            agent.name
        )),
        Some(_) => Ok(()),
    }
}

/// The agent `name` of a kept manifest, with the model it runs on and that model's provider.
pub fn running<'a>(
    manifest: &'a Manifest,
    name: &str,
) -> Option<(&'a Agent, &'a Model, &'a Provider)> {
    let agent = manifest.agents.iter().find(|each| each.name == name)?;
    let model = manifest
        .models
        .iter()
        .find(|each| each.name == agent.model)?;
    let provider = manifest
        .providers
        .iter()
        .find(|each| each.name == model.provider)?;
    Some((agent, model, provider))
}
