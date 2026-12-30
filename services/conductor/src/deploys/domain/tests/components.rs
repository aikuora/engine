use serde_json::{Value, json};

use super::{agent, parsed, refusal, refused_with};

/// `agent()` with an assistant that shows a ticket, whose data holds its lines.
fn showing() -> Value {
    let mut manifest = agent();
    manifest["components"] = json!([{
        "name": "ticket",
        "description": "One support ticket.",
        "data": {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": {
                "id": {"type": "string", "pattern": "^T"},
                "lines": {"type": "array", "items": {
                    "type": "object",
                    "properties": {"saidBy": {"type": "string"}},
                    "additionalProperties": false
                }}
            },
            "required": ["id"],
            "additionalProperties": false
        }
    }]);
    manifest["agents"][0]["components"] = json!(["ticket"]);
    manifest
}

/// The refusal of `showing()` with `wrong` at `pointer`.
fn refusal_with(pointer: &str, wrong: Value) -> String {
    let mut manifest = showing();
    *manifest.pointer_mut(pointer).unwrap() = wrong;
    refusal(&manifest)
}

#[test]
fn an_agent_shows_the_components_it_names_and_an_earlier_manifest_stays_as_it_is() {
    let manifest = parsed(&showing()).unwrap();
    assert_eq!(manifest.components[0].name, "ticket");
    assert_eq!(manifest.agents[0].components, ["ticket".to_owned()]);
    let earlier = serde_json::to_value(parsed(&agent()).unwrap()).unwrap();
    assert_eq!(earlier["agents"][0].get("components"), None);
}

#[test]
fn a_component_is_refused_naming_the_reason() {
    for (pointer, wrong, why) in [
        ("/components/0/name", json!("Ticket"), "`Ticket`"),
        (
            "/components/0/name",
            json!("record"),
            "every agent can show",
        ),
        ("/components/0/name", json!("media"), "every agent can show"),
        ("/components/0/description", json!(""), "its description"),
        ("/components/0/data", json!("text"), "invalid type"),
        (
            "/components/0/data",
            json!({}),
            "is not an object that says",
        ),
        (
            "/components/0/data/additionalProperties",
            json!(true),
            "is not an object that says",
        ),
        (
            "/components/0/data/properties/lines/items/additionalProperties",
            json!(true),
            "an object in its data",
        ),
        (
            "/agents/0/components",
            json!(["ghost"]),
            "component `ghost`",
        ),
        ("/agents/0/components", json!(["ticket", "ticket"]), "twice"),
    ] {
        let refusal = refusal_with(pointer, wrong.clone());
        assert!(refusal.contains(why), "{pointer} {wrong}: {refusal}");
    }
    let mut twice = showing();
    let ticket = twice["components"][0].clone();
    twice["components"].as_array_mut().unwrap().push(ticket);
    assert!(refusal(&twice).contains("component `ticket` is declared twice"));
}

#[test]
fn a_field_that_is_not_checked_whole_or_cannot_be_named_is_refused() {
    let field = "/components/0/data/properties/lines/items/properties";
    for (wrong, why) in [
        (json!({"said by": {}}), "field `said by`"),
        (json!({"@path": {}}), "field `@path`"),
        (json!({"a": {"$ref": "#"}}), "uses `$ref`"),
        (
            json!({"a": {"patternProperties": {"^a": {}}}}),
            "uses `patternProperties`",
        ),
        (
            json!({"a": {"unevaluatedItems": false}}),
            "uses `unevaluatedItems`",
        ),
        (json!({"a": {"format": "jwt"}}), "format `jwt`"),
        (
            json!({"a": {"type": ["object", "null"]}}),
            "an object in its data",
        ),
        (
            json!({"a": {"description": "a".repeat(16 * 1024)}}),
            "at most 16384",
        ),
    ] {
        let refusal = refusal_with(field, wrong.clone());
        assert!(refusal.contains(why), "{wrong}: {refusal}");
    }
}

#[test]
fn components_patterns_and_levels_have_limits() {
    let patterns = |count: usize| json!({"a": {"type": "string", "anyOf": vec![json!({"pattern": "^a"}); count]}});
    let formats = |count: usize| json!({"a": {"type": "string", "anyOf": vec![json!({"format": "date"}); count]}});
    let deep = |levels: usize| {
        (0..levels).fold(
            json!({"type": "null"}),
            |held, _| json!({"type": "array", "items": held}),
        )
    };
    let field = "/components/0/data/properties";
    for (at_limit, past, why) in [
        (patterns(16), patterns(17), "17 patterns; at most 16"),
        (formats(64), formats(65), "65 formats; at most 64"),
        (
            json!({"a": deep(14)}),
            json!({"a": deep(15)}),
            "over 16 levels",
        ),
    ] {
        let mut manifest = showing();
        *manifest.pointer_mut(field).unwrap() = at_limit;
        assert!(parsed(&manifest).is_ok(), "{}", refusal(&manifest));
        let refusal = refusal_with(field, past);
        assert!(refusal.contains(why), "{refusal}");
    }
    let mut many = showing();
    let names: Vec<String> = (0..33).map(|each| format!("part_{each}")).collect();
    many["components"] = names
        .iter()
        .map(|name| {
            let mut part = many["components"][0].clone();
            part["name"] = json!(name);
            part
        })
        .collect();
    many["agents"][0]["components"] = json!(names[..32]);
    assert!(parsed(&many).is_ok());
    many["agents"][0]["components"] = json!(names);
    assert!(refusal(&many).contains("has 33 components; at most 32"));
}

#[test]
fn a_tool_named_show_is_refused_only_beside_components() {
    let mut named = agent();
    named["tools"][0]["name"] = json!("show");
    named["agents"][0]["tools"] = json!(["show"]);
    assert!(parsed(&named).is_ok());
    named["agents"][0]["components"] = json!([]);
    assert!(parsed(&named).is_ok());
    named["components"] = showing()["components"].clone();
    named["agents"][0]["components"] = json!(["ticket"]);
    assert!(refusal(&named).contains("its tool `show`"));
    refused_with("/agents/0/components", json!("ticket"), "invalid type");
}

/// Criterion 2: no datum the component does not declare has a place to hide in one it does.
#[test]
fn every_value_says_what_it_takes_and_what_a_schema_library_writes_is_accepted() {
    let field = "/components/0/data/properties/lines/items/properties";
    let text = json!({"type": "string"});
    let closed =
        json!({"type": "object", "properties": {"a": text}, "additionalProperties": false});
    for wrong in [
        json!({}),
        json!(true),
        json!({"description": "Anything."}),
        json!({"type": "object", "additionalProperties": true}),
        json!({"type": "object", "additionalProperties": text}),
        json!({"type": "array"}),
        json!({"type": "array", "prefixItems": [text]}),
        json!({"type": "array", "items": {}}),
        json!({"anyOf": [text, {}]}),
        json!({"anyOf": [text, {"type": "array", "items": {"type": "object"}}]}),
        json!({"allOf": [{"maxLength": 3}]}),
    ] {
        let refusal = refusal_with(field, json!({"a": wrong}));
        assert!(
            refusal.contains("its data does not say") || refusal.contains("takes anything"),
            "{wrong}: {refusal}"
        );
    }
    for right in [
        closed.clone(),
        json!({"type": ["string", "null"], "maxLength": 9}),
        json!({"anyOf": [closed, {"type": "null"}]}),
        json!({"oneOf": [{"const": "a"}, {"enum": [1, null]}]}),
        json!({"type": "string", "allOf": [{"pattern": "^a"}, {"pattern": "b$"}]}),
        json!({"allOf": [{"type": "string"}, {"maxLength": 3}]}),
        json!({"type": "array", "prefixItems": [text], "items": false}),
    ] {
        let mut manifest = showing();
        *manifest.pointer_mut(field).unwrap() = json!({"a": right});
        assert!(parsed(&manifest).is_ok(), "{right}: {}", refusal(&manifest));
    }
}
