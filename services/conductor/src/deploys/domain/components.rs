//! The components a manifest declares, the builder's own parts of a screen: their names, the JSON
//! Schema of the data each takes, which must be closed so no undeclared datum ever reaches the app,
//! and the agents that may show them.

use serde_json::{Map, Value};

use crate::trees::{FORMATS, KINDS, SHOW};

use super::check::{ITEMS_MAX, at_most, name, shown, twice, unique};
use super::manifest::{
    AGENT_COMPONENTS_MAX, Agent, Component, DATA_FORMATS_MAX, DATA_LEVELS_MAX, DATA_PATTERNS_MAX,
    DESCRIPTION_MAX_CHARS, INPUT_MAX_BYTES, Manifest,
};

/// The keywords that hold one schema, a list of them, and one for each name.
const ONE: [&str; 4] = ["additionalProperties", "items", "not", "propertyNames"];
const LISTS: [&str; 4] = ["allOf", "anyOf", "oneOf", "prefixItems"];
const NAMED: &str = "properties";
/// Every other keyword a schema of data may use. The rest are refused: a reference, which would
/// open another place, those whose check grows with each level they are nested, and those nobody
/// checks, which a builder would believe are.
const PLAIN: [&str; 27] = [
    "$comment",
    "$schema",
    "const",
    "contentEncoding",
    "contentMediaType",
    "default",
    "deprecated",
    "description",
    "enum",
    "examples",
    "exclusiveMaximum",
    "exclusiveMinimum",
    "format",
    "maxItems",
    "maxLength",
    "maxProperties",
    "maximum",
    "minItems",
    "minLength",
    "minProperties",
    "minimum",
    "multipleOf",
    "pattern",
    "readOnly",
    "required",
    "title",
    "type",
];
/// The components of a manifest whose fields are all known.
pub fn check_components(manifest: &Manifest) -> Result<(), String> {
    let components = &manifest.components;
    at_most("components", components.len(), ITEMS_MAX)?;
    unique(
        "component",
        components.iter().map(|each| each.name.as_str()),
    )?;
    for component in components {
        check_component(component)
            .map_err(|why| format!("the component `{}`: {why}", shown(&component.name)))?;
    }
    Ok(())
}

fn check_component(component: &Component) -> Result<(), String> {
    name("component", &component.name)?;
    if KINDS.contains(&component.name.as_str()) || component.name == crate::trees::COMPONENT {
        return Err("its name is a part every agent can show already; give it another".to_owned());
    }
    if !(1..=DESCRIPTION_MAX_CHARS).contains(&component.description.chars().count()) {
        return Err(format!(
            "its description must have 1 to {DESCRIPTION_MAX_CHARS} characters"
        ));
    }
    check_data(&component.data)
}

fn check_data(data: &Map<String, Value>) -> Result<(), String> {
    let size = serde_json::to_string(data).map_or(usize::MAX, |text| text.len());
    if size > INPUT_MAX_BYTES {
        return Err(format!(
            "its data's schema has {size} bytes; at most {INPUT_MAX_BYTES} are allowed"
        ));
    }
    if data.get("type").and_then(Value::as_str) != Some("object")
        || data.get("additionalProperties") != Some(&Value::Bool(false))
    {
        return Err(
            "its data is not an object that says `\"additionalProperties\": false`".to_owned(),
        );
    }
    let mut used = Used::default();
    closed(data, 1, &mut used)?;
    for (what, count, limit) in [
        ("patterns", used.patterns, DATA_PATTERNS_MAX),
        ("formats", used.formats, DATA_FORMATS_MAX),
    ] {
        if count > limit {
            return Err(format!(
                "its data has {count} {what}; at most {limit} are allowed"
            ));
        }
    }
    Ok(())
}

/// How many patterns and formats a schema has, each run over every text it is for.
#[derive(Default)]
struct Used {
    patterns: usize,
    formats: usize,
}

/// Whether `schema` takes objects and says of every field it does not name whether it takes it: none
/// beside the fields it names, or, when it names none, what each holds.
fn says_every_field(schema: &Map<String, Value>) -> bool {
    let others = schema.get("additionalProperties");
    if schema.contains_key(NAMED) {
        return others == Some(&Value::Bool(false));
    }
    let object = match schema.get("type") {
        Some(Value::String(kind)) => kind == "object",
        Some(Value::Array(kinds)) => kinds.iter().any(|kind| kind == "object"),
        _ => false,
    };
    !object || others.is_some()
}

/// Whether `schema` uses only the keywords it may, and no format nobody checks.
fn check_keywords(schema: &Map<String, Value>) -> Result<(), String> {
    let known = |keyword: &str| {
        let holding = ONE.iter().chain(&LISTS).chain([&NAMED]);
        holding.chain(&PLAIN).any(|each| *each == keyword)
    };
    if let Some(keyword) = schema.keys().find(|keyword| !known(keyword)) {
        return Err(format!(
            "its data uses `{}`, which is not one of the JSON Schema keywords it may",
            shown(keyword)
        ));
    }
    if let Some(Value::String(format)) = schema.get("format")
        && !FORMATS.contains(&format.as_str())
        && !schema.contains_key("pattern")
    {
        return Err(format!(
            "its data has the format `{}`, which is not checked: give it a pattern",
            shown(format)
        ));
    }
    Ok(())
}

/// Whether `schema`, and each schema within it, says every field it takes, within the levels a
/// schema may have; the patterns and formats found are added to `used`.
fn closed(schema: &Map<String, Value>, level: usize, used: &mut Used) -> Result<(), String> {
    if level > DATA_LEVELS_MAX {
        return Err(format!(
            "its data's schema has over {DATA_LEVELS_MAX} levels"
        ));
    }
    check_keywords(schema)?;
    used.patterns += usize::from(schema.contains_key("pattern"));
    used.formats += usize::from(schema.contains_key("format"));
    if let Some(Value::Object(fields)) = schema.get(NAMED) {
        for field in fields.keys() {
            check_field(field)?;
        }
    }
    if !says_every_field(schema) {
        return Err(
            "an object in its data does not say `\"additionalProperties\": false`".to_owned(),
        );
    }
    for held in within(schema) {
        closed(held, level + 1, used)?;
    }
    Ok(())
}

/// The schemas `schema` holds; what is no schema object holds none.
fn within(schema: &Map<String, Value>) -> impl Iterator<Item = &Map<String, Value>> {
    let one = ONE.into_iter().filter_map(|keyword| schema.get(keyword));
    let lists = LISTS
        .into_iter()
        .filter_map(|keyword| schema.get(keyword)?.as_array())
        .flatten();
    let named = schema
        .get(NAMED)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::values);
    one.chain(lists).chain(named).filter_map(Value::as_object)
}

/// A field's name: a letter, then letters, digits or `_`, up to 64 in all.
fn check_field(field: &str) -> Result<(), String> {
    let mut characters = field.chars();
    let named = characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && field.len() <= 64
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_');
    if named {
        Ok(())
    } else {
        Err(format!(
            "its field `{}` is not a letter, then up to 63 letters, digits or `_`",
            shown(field)
        ))
    }
}

/// The components `agent` may show, each declared once, beside no tool named as the one that shows
/// them; an agent with a tool of that name and no component keeps its tool, and shows no screen.
pub fn check_shown(manifest: &Manifest, agent: &Agent) -> Result<(), String> {
    let components = &agent.components;
    let refused = |why: String| Err(format!("the agent `{}` {why}", agent.name));
    if components.len() > AGENT_COMPONENTS_MAX {
        return refused(format!(
            "has {} components; at most {AGENT_COMPONENTS_MAX} are allowed",
            components.len()
        ));
    }
    if let Some(again) = twice(components.iter().map(String::as_str)) {
        return refused(format!("has the component `{}` twice", shown(again)));
    }
    if let Some(unknown) = components
        .iter()
        .find(|name| manifest.components.iter().all(|each| each.name != **name))
    {
        return refused(format!(
            "has the component `{}`, which the manifest does not declare",
            shown(unknown)
        ));
    }
    if !components.is_empty() && agent.tools.iter().any(|tool| tool == SHOW) {
        return refused(format!(
            "has components, and its tool `{SHOW}` is the name it shows them by: give the tool another name"
        ));
    }
    Ok(())
}
