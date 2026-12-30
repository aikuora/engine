//! The check of a component's data against the schema its builder declared: the one use of
//! `jsonschema` in the engine. A schema opens no file and no address, and its patterns run on an
//! engine whose time grows only with the text, so no schema makes the check slow.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use jsonschema::{PatternOptions, Validator};
use serde_json::{Map, Value, json};

use super::super::domain::screen::Component;
use super::super::ports::DataCheck;

/// The most bytes a pattern takes once it is prepared to run, and its working memory.
const PATTERN_MAX_BYTES: usize = 64 * 1024;
const PATTERN_WORK_BYTES: usize = 1024 * 1024;
/// The most characters of a reason, which names a field the model wrote.
const REASON_MAX_CHARS: usize = 512;

/// The keywords whose failure gathers one error for each thing in each of their schemas, with no
/// bound, so why data breaks them is never asked of the library.
const GATHERING: [&str; 3] = ["anyOf", "not", "oneOf"];

/// The check of the data of one screen: each component's schema is prepared once, the first time.
#[derive(Default)]
pub struct SchemaCheck {
    prepared: RefCell<HashMap<String, Validator>>,
}

/// `schema` ready to check data.
fn prepare(schema: &Value) -> Result<Validator, String> {
    jsonschema::draft202012::options()
        .should_validate_formats(true)
        .with_pattern_options(
            PatternOptions::regex()
                .size_limit(PATTERN_MAX_BYTES)
                .dfa_size_limit(PATTERN_WORK_BYTES),
        )
        .build(schema)
        .map_err(|error| cut(&error.to_string()))
}

fn cut(reason: &str) -> String {
    let reason = reason.replace('\0', "\u{FFFD}");
    reason.chars().take(REASON_MAX_CHARS).collect()
}

/// Whether `schema` can check data: why it cannot, for the builder who wrote it.
pub fn check_schema(schema: &Map<String, Value>) -> Result<(), String> {
    prepare(&Value::Object(schema.clone())).map(drop)
}

/// `schema` without the keywords that gather errors, in it and in each schema it holds: what breaks
/// it breaks `schema` too, and it stops at the first error. A choice between one form and nothing,
/// as an optional field is written, is kept as that form.
fn stopping(schema: &Value) -> Value {
    let Value::Object(keywords) = schema else {
        return schema.clone();
    };
    let kept = keywords
        .iter()
        .filter(|(keyword, _)| !GATHERING.contains(&keyword.as_str()));
    let mut kept: Map<String, Value> = kept
        .map(|(keyword, held)| (keyword.clone(), stopping_within(keyword, held)))
        .collect();
    if let Some(form) = keywords.get("anyOf").and_then(optional) {
        let all = kept
            .entry("allOf")
            .or_insert_with(|| Value::Array(Vec::new()));
        all.as_array_mut()
            .into_iter()
            .for_each(|all| all.push(form.clone()));
    }
    Value::Object(kept)
}

/// What the keyword `keyword` holds, each schema in it as `stopping` leaves it.
fn stopping_within(keyword: &str, held: &Value) -> Value {
    match (keyword, held) {
        ("properties", Value::Object(fields)) => fields
            .iter()
            .map(|(name, field)| (name.clone(), stopping(field)))
            .collect(),
        ("allOf" | "prefixItems", Value::Array(schemas)) => schemas.iter().map(stopping).collect(),
        ("additionalProperties" | "items" | "propertyNames", held) => stopping(held),
        (_, held) => held.clone(),
    }
}

/// The one form of `forms` beside `null`, taking `null` too; none when there are more, or when it
/// says more of a `null` than its type.
fn optional(forms: &Value) -> Option<Value> {
    let null = json!({"type": "null"});
    let [form, other] = forms.as_array()?.as_slice() else {
        return None;
    };
    let form = if *other == null { form } else { return None };
    let kind = form.get("type").filter(|kind| kind.is_string())?;
    if ["allOf", "const", "enum"]
        .iter()
        .any(|each| form.get(each).is_some())
    {
        return None;
    }
    let mut widened = stopping(form);
    widened["type"] = json!([kind, "null"]);
    Some(widened)
}

/// Why `data` breaks `schema`: the field and the rule, never the value.
fn broken(schema: &Map<String, Value>, data: &Value) -> Result<String, String> {
    let schema = Value::Object(schema.clone());
    if let Err(error) = prepare(&stopping(&schema))?.validate(data) {
        let place = error.instance_path().to_string();
        let rule = error.masked_with("its value").to_string();
        return Ok(cut(&if place.is_empty() {
            rule
        } else {
            format!("`{place}`: {rule}")
        }));
    }
    let fields = schema["properties"].as_object().into_iter().flatten();
    for (name, field) in fields {
        if let Some(value) = data.get(name)
            && !prepare(field)?.is_valid(value)
        {
            return Ok(format!(
                "`/{name}`: it is none of the forms its schema gives"
            ));
        }
    }
    Ok("it is none of the forms its schema gives".to_owned())
}

impl DataCheck for SchemaCheck {
    fn fits(&self, component: &Component, data: &Value) -> Result<(), String> {
        let mut prepared = self.prepared.borrow_mut();
        let validator = match prepared.entry(component.name.clone()) {
            Entry::Occupied(ready) => ready.into_mut(),
            Entry::Vacant(place) => place.insert(prepare(&Value::Object(component.data.clone()))?),
        };
        if validator.is_valid(data) {
            return Ok(());
        }
        Err(broken(&component.data, data).unwrap_or_else(|why| why))
    }
}

#[cfg(test)]
mod tests;
