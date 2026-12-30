//! `show`, what every agent offers its model beside its tools: how it is
//! described, so that a small model fills it right, with each of the agent's components as an option
//! of its own.

use protocol::Tool;
use serde_json::{Map, Value, json};

use crate::trees::{COMPONENT, Component, SHOW};

const ABOUT: &str = "\
Shows the person data on their screen instead of a text: a table, a record, or one of the app's own \
components. Use it when the answer is data; answer with text when it is a sentence. Call it once, with \
everything the answer needs, using the data exactly as you have it, and then add only what the screen \
does not say.

- One object the person asked about: the component for its class if there is one, or else a `record`.
- Several objects of the same class: one `collection`, even when a component exists for that class.";

/// What a component's option adds to what the builder wrote of it.
const OWN: &str = "Only for one object the person asked about. A datum that is not in `data` is \
refused: it can only be shown beside the component.";

/// What an agent shows on a screen: its components, and the name of the catalog they and the
/// engine's own kinds are.
#[derive(Debug, Clone, PartialEq)]
pub struct Shows {
    pub components: Vec<Component>,
    pub catalog: String,
}

impl Shows {
    /// What `agent` of the project version `version` shows.
    pub fn new(version: &str, agent: &str, components: Vec<Component>) -> Self {
        Self {
            components,
            catalog: format!("urn:aikuora:catalog:{version}:{agent}"),
        }
    }
}

/// `show` as a model is offered it, for an agent with `components`. Each part is described once and
/// referred to wherever it may go, since every call of the model carries it.
pub fn show(components: &[Component]) -> Tool {
    let text = json!({"type": "string"});
    let datum = json!({"type": ["string", "number", "boolean", "null"]});
    let mut parts = Map::new();
    let mut add = |name: &str, part: Value| parts.insert(name.to_owned(), part);
    add(
        "text",
        part("text", "A paragraph.", &[("text", text.clone())]),
    );
    add(
        "value",
        part(
            "value",
            "One datum with its name.",
            &[("label", text.clone()), ("value", datum.clone())],
        ),
    );
    for component in components {
        add(&component.name, own(component));
    }
    let own = components.iter().map(|component| component.name.as_str());
    let mut taken: Vec<&str> = ["text", "value"].into_iter().chain(own).collect();
    add(
        "record",
        titled("record", "One thing with its data.", &taken),
    );
    add("collection", collection(&text, &datum));
    taken.extend(["record", "collection"]);
    add(
        "group",
        titled("group", "Parts that belong together.", &taken),
    );
    taken.push("group");
    Tool {
        name: SHOW.to_owned(),
        description: ABOUT.to_owned(),
        input_schema: json!({
            "type": "object",
            "properties": {"title": text, "content": any_of(&taken)},
            "required": ["content"],
            "additionalProperties": false,
            "$defs": parts
        }),
    }
}

/// Whether `offered` is the engine's `show`, and not a tool of a builder's that has its name: a turn
/// goes on with the one it offered, whatever version is the newest by then.
pub fn is_show(offered: &Tool) -> bool {
    let kind = offered
        .input_schema
        .pointer("/$defs/collection/properties/kind/enum/0");
    offered.name == SHOW && kind.is_some_and(|kind| kind == "collection")
}

/// A list of parts, each one of those `names` names.
fn any_of(names: &[&str]) -> Value {
    let parts: Vec<Value> = names
        .iter()
        .map(|name| json!({"$ref": format!("#/$defs/{name}")}))
        .collect();
    json!({"type": "array", "items": {"anyOf": parts}})
}

fn collection(text: &Value, datum: &Value) -> Value {
    let columns = json!({"type": "array", "items": text});
    let rows = json!({"type": "array", "items": {"type": "array", "items": datum}});
    part_with(
        "collection",
        "Many things of one class. `columns` names each datum once, and every row has one value per \
         column.",
        (
            &[("columns", columns), ("rows", rows)],
            &[("title", text.clone())],
        ),
    )
}

/// A field of a part: its name and its schema.
type Field<'a> = (&'a str, Value);

/// The schema of a part of the kind `kind`, with each of `required`, and `optional` too.
fn part_with(kind: &str, about: &str, (required, optional): (&[Field<'_>], &[Field<'_>])) -> Value {
    let mut properties = json!({"kind": {"type": "string", "enum": [kind]}});
    for (name, schema) in required.iter().chain(optional) {
        properties[*name] = schema.clone();
    }
    let names: Vec<&str> = std::iter::once("kind")
        .chain(required.iter().map(|(name, _)| *name))
        .collect();
    json!({
        "type": "object",
        "description": about,
        "properties": properties,
        "required": names,
        "additionalProperties": false
    })
}

fn part(kind: &str, about: &str, required: &[Field<'_>]) -> Value {
    part_with(kind, about, (required, &[]))
}

fn titled(kind: &str, about: &str, parts: &[&str]) -> Value {
    let content = any_of(parts);
    part_with(
        kind,
        about,
        (
            &[("content", content)],
            &[("title", json!({"type": "string"}))],
        ),
    )
}

/// The option that shows `component`, with the schema of its data as the builder declared it.
fn own(component: &Component) -> Value {
    let mut data = component.data.clone();
    data.remove("$schema");
    part(
        COMPONENT,
        &format!("{} {OWN}", component.description),
        &[
            ("name", json!({"type": "string", "enum": [component.name]})),
            ("data", Value::Object(data)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket() -> Component {
        let data = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": {"id": {"type": "string"}},
            "required": ["id"],
            "additionalProperties": false
        });
        Component {
            name: "ticket".to_owned(),
            description: "One support ticket.".to_owned(),
            data: data.as_object().unwrap().clone(),
        }
    }

    /// The parts the list `content` takes, by the names they are defined with.
    fn taken(content: &Value) -> Vec<&str> {
        let options = content["items"]["anyOf"].as_array().unwrap();
        options
            .iter()
            .map(|option| option["$ref"].as_str().unwrap().rsplit('/').next().unwrap())
            .collect()
    }

    #[test]
    fn each_component_is_an_option_with_its_name_its_description_and_its_data() {
        let schema = show(&[ticket()]).input_schema;
        assert_eq!(
            taken(&schema["properties"]["content"]),
            ["text", "value", "ticket", "record", "collection", "group"]
        );
        let option = &schema["$defs"]["ticket"];
        let about = option["description"].as_str().unwrap();
        assert!(about.starts_with("One support ticket."));
        assert_eq!(option["properties"]["kind"]["enum"], json!(["component"]));
        assert_eq!(option["properties"]["name"]["enum"], json!(["ticket"]));
        assert_eq!(
            option["properties"]["data"],
            json!({"type": "object", "properties": {"id": {"type": "string"}},
                   "required": ["id"], "additionalProperties": false})
        );
        assert_eq!(
            taken(&schema["$defs"]["record"]["properties"]["content"]),
            ["text", "value", "ticket"]
        );
    }

    /// Every call of every agent's model carries it, so what it weighs is kept in sight.
    #[test]
    fn an_agent_with_no_component_shows_only_the_kinds_of_the_engine_in_a_few_bytes() {
        let tool = show(&[]);
        assert_eq!(
            taken(&tool.input_schema["properties"]["content"]),
            ["text", "value", "record", "collection", "group"]
        );
        assert!(tool.description.len() + tool.input_schema.to_string().len() < 2_560);
    }
}
