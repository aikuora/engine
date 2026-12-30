//! The check of a component's data against the schema its builder declared: the one use of
//! `jsonschema` in the engine. A schema opens no file and no address, and its patterns run on an
//! engine whose time grows only with the text, so no schema makes the check slow.

use std::cell::RefCell;
use std::collections::HashMap;

use jsonschema::{PatternOptions, Validator};
use serde_json::{Map, Value};

use super::super::domain::screen::Component;
use super::super::ports::DataCheck;

/// The most bytes a pattern takes once it is prepared to run, and its working memory.
const PATTERN_MAX_BYTES: usize = 64 * 1024;
const PATTERN_WORK_BYTES: usize = 1024 * 1024;
/// The most characters of a reason, which names a field the model wrote.
const REASON_MAX_CHARS: usize = 512;

/// The check of the data of one screen: each component's schema is prepared once, the first time.
#[derive(Default)]
pub struct SchemaCheck {
    prepared: RefCell<HashMap<String, Validator>>,
}

/// `schema` ready to check data.
fn prepare(schema: &Map<String, Value>) -> Result<Validator, String> {
    jsonschema::draft202012::options()
        .should_validate_formats(true)
        .with_pattern_options(
            PatternOptions::regex()
                .size_limit(PATTERN_MAX_BYTES)
                .dfa_size_limit(PATTERN_WORK_BYTES),
        )
        .build(&Value::Object(schema.clone()))
        .map_err(|error| cut(&error.to_string()))
}

fn cut(reason: &str) -> String {
    let reason = reason.replace('\0', "\u{FFFD}");
    reason.chars().take(REASON_MAX_CHARS).collect()
}

/// Whether `schema` can check data: why it cannot, for the builder who wrote it.
pub fn check_schema(schema: &Map<String, Value>) -> Result<(), String> {
    prepare(schema).map(drop)
}

/// Why `data` breaks what `validator` checks: the field and the rule, never the value.
fn broken(validator: &Validator, data: &Value) -> Result<(), String> {
    validator.validate(data).map_err(|error| {
        let place = error.instance_path().to_string();
        let rule = error.masked_with("its value").to_string();
        cut(&if place.is_empty() {
            rule
        } else {
            format!("`{place}`: {rule}")
        })
    })
}

impl DataCheck for SchemaCheck {
    fn fits(&self, component: &Component, data: &Value) -> Result<(), String> {
        let mut prepared = self.prepared.borrow_mut();
        if let Some(validator) = prepared.get(&component.name) {
            return broken(validator, data);
        }
        let validator = prepare(&component.data)?;
        let fits = broken(&validator, data);
        prepared.insert(component.name.clone(), validator);
        fits
    }
}

#[cfg(test)]
mod tests;
