//! An input a tool takes, made from the JSON Schema a request gives it, so whoever talks to the
//! test model can copy a message that works.

use serde_json::{Map, Value, json};

/// How deep an example goes into a schema, so one that refers to itself ends.
const MAX_DEPTH: usize = 8;

/// The longest text and list an example grows to, whatever least length a schema asks for.
const MAX_LENGTH: usize = 1_000;

/// What an example text says when the schema asks for nothing in particular.
const TEXT: &str = "text";

/// A text of each format a schema may name.
const FORMATS: [(&str, &str); 6] = [
    ("date", "2026-01-31"),
    ("date-time", "2026-01-31T09:00:00Z"),
    ("time", "09:00:00Z"),
    ("email", "someone@example.com"),
    ("uri", "https://example.com"),
    ("uuid", "7f2c1a90-5b3d-4e6f-8a1b-2c3d4e5f6a7b"),
];

/// An input `schema` takes: the fields it requires, or its only field when it requires none. What
/// the schema itself gives (`const`, `default`, `examples`, `enum`) is used first. A text that has
/// to match a `pattern` is right only when the schema gives one.
pub fn input(schema: &Value) -> Value {
    value(schema, schema, 0)
}

fn value(root: &Value, schema: &Value, depth: usize) -> Value {
    if depth > MAX_DEPTH {
        return Value::Null;
    }
    if let Some(given) = given(schema) {
        return given.clone();
    }
    if let Some(inner) = referred(root, schema).or_else(|| variant(schema)) {
        return value(root, inner, depth + 1);
    }
    match kind(schema, depth) {
        "string" => json!(text(schema)),
        "integer" => number(schema, true),
        "number" => number(schema, false),
        "boolean" => json!(true),
        "array" => array(root, schema, depth),
        "null" => Value::Null,
        _ => object(root, schema, depth),
    }
}

/// The value the schema itself gives, if any.
fn given(schema: &Value) -> Option<&Value> {
    schema
        .get("const")
        .or_else(|| schema.get("default"))
        .or_else(|| schema.get("examples")?.get(0))
        .or_else(|| schema.get("enum")?.get(0))
}

/// The part of `root` that `schema` refers to, if it refers to one.
fn referred<'a>(root: &'a Value, schema: &Value) -> Option<&'a Value> {
    root.pointer(schema.get("$ref")?.as_str()?.strip_prefix('#')?)
}

/// The first of the schemas `schema` lets a value follow that takes more than `null`.
fn variant(schema: &Value) -> Option<&Value> {
    let variants = schema.get("anyOf").or_else(|| schema.get("oneOf"))?;
    variants
        .as_array()?
        .iter()
        .find(|variant| variant["type"] != "null")
}

/// The type of value to make. A schema that names none takes any, so a text; but a tool's whole
/// input, and what has fields, is an object.
fn kind(schema: &Value, depth: usize) -> &str {
    let named = match &schema["type"] {
        Value::Array(kinds) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|kind| *kind != "null"),
        kind => kind.as_str(),
    };
    let fields = depth == 0 || schema.get("properties").is_some();
    named.unwrap_or(if fields { "object" } else { "string" })
}

fn text(schema: &Value) -> String {
    let format = schema["format"].as_str().unwrap_or_default();
    if let Some((_, text)) = FORMATS.iter().find(|(name, _)| *name == format) {
        return (*text).to_owned();
    }
    let least = length(schema, "minLength").unwrap_or(0).max(TEXT.len());
    let most = length(schema, "maxLength").unwrap_or(MAX_LENGTH);
    TEXT.chars().cycle().take(least.min(most)).collect()
}

fn length(schema: &Value, limit: &str) -> Option<usize> {
    let length = usize::try_from(schema.get(limit)?.as_u64()?).unwrap_or(MAX_LENGTH);
    Some(length.min(MAX_LENGTH))
}

/// `1`, or else the first number near the schema's own limits that it takes.
fn number(schema: &Value, whole: bool) -> Value {
    let limit = |name: &str| schema.get(name).and_then(Value::as_f64);
    let step = limit("multipleOf").unwrap_or(if whole { 1.0 } else { 0.0 });
    let takes = |number: f64| {
        limit("minimum").is_none_or(|least| number >= least)
            && limit("exclusiveMinimum").is_none_or(|least| number > least)
            && limit("maximum").is_none_or(|most| number <= most)
            && limit("exclusiveMaximum").is_none_or(|most| number < most)
            && (step <= 0.0 || (number / step).fract() == 0.0)
    };
    let low = limit("minimum").or_else(|| limit("exclusiveMinimum"));
    let high = limit("maximum").or_else(|| limit("exclusiveMaximum"));
    let middle = low.zip(high).map(|(low, high)| f64::midpoint(low, high));
    let up = if step > 0.0 { step } else { 1.0 };
    let near = [
        low.map(|low| (low / up).ceil() * up),
        low.map(|low| (low / up).floor() * up + up),
        high.map(|high| (high / up).floor() * up),
        high.map(|high| (high / up).ceil() * up - up),
        middle,
    ];
    let number = [1.0, up]
        .into_iter()
        .chain(near.into_iter().flatten())
        .find(|number| takes(*number))
        .unwrap_or(1.0);
    // Read back from its shortest text, so a whole number is written with no decimals.
    serde_json::from_str(&number.to_string()).unwrap_or_else(|_| json!(1))
}

/// A list of as many items as the schema asks for, and of one when it asks for none but takes it.
fn array(root: &Value, schema: &Value, depth: usize) -> Value {
    let least = length(schema, "minItems").unwrap_or(0).max(1);
    let most = length(schema, "maxItems").unwrap_or(MAX_LENGTH);
    let item = value(root, &schema["items"], depth + 1);
    Value::Array(vec![item; least.min(most)])
}

fn object(root: &Value, schema: &Value, depth: usize) -> Value {
    let mut names = required(schema);
    if names.is_empty() {
        names.extend(only_field(schema));
    }
    let fields: Map<String, Value> = names
        .into_iter()
        .map(|name| {
            let field = value(root, &schema["properties"][name], depth + 1);
            (name.to_owned(), field)
        })
        .collect();
    Value::Object(fields)
}

/// The names of the fields `schema` requires.
pub fn required(schema: &Value) -> Vec<&str> {
    let names = schema["required"].as_array();
    names
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// The name of `schema`'s field, when it has only one.
pub fn only_field(schema: &Value) -> Option<&str> {
    let mut names = schema["properties"].as_object()?.keys();
    let first = names.next()?;
    names.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::input;

    #[test]
    fn an_example_holds_what_the_schema_requires_or_its_only_field() {
        for (schema, example) in [
            (json!({}), json!({})),
            (json!({"type": "object"}), json!({})),
            (
                json!({"properties": {"a": {"type": "string"}}}),
                json!({"a": "text"}),
            ),
            (
                json!({"properties": {"a": {"type": "string"}, "b": {"type": "string"}}}),
                json!({}),
            ),
            (
                json!({
                    "properties": {"a": {"type": "string"}, "b": {"type": "integer"}},
                    "required": ["b"],
                }),
                json!({"b": 1}),
            ),
        ] {
            assert_eq!(input(&schema), example, "{schema}");
        }
    }

    /// Each field a tool may require gets a value its own schema takes, judged by a JSON Schema
    /// validator.
    #[test]
    fn an_example_is_an_input_the_schema_takes() {
        let fields: Value = json!({
            "short": {"type": "string", "maxLength": 2},
            "long": {"type": "string", "minLength": 9},
            "day": {"type": "string", "format": "date"},
            "chosen": {"enum": ["low", "high"]},
            "fixed": {"const": 7},
            "patterned": {"type": "string", "pattern": "^[A-Z]{3}$", "examples": ["ABC"]},
            "maybe": {"type": ["null", "number"]},
            "either": {"anyOf": [{"type": "null"}, {"type": "boolean"}]},
            "least": {"type": "integer", "minimum": 18, "maximum": 18},
            "above": {"type": "integer", "exclusiveMinimum": 4},
            "below": {"type": "integer", "exclusiveMaximum": 0},
            "between": {"type": "number", "exclusiveMinimum": 0, "exclusiveMaximum": 0.5},
            "tens": {"type": "integer", "minimum": 15, "multipleOf": 10},
            "list": {"type": "array", "minItems": 2, "items": {"type": "integer"}},
            "none": {"type": "array", "maxItems": 0},
            "nested": {"type": "object", "properties": {"x": {"type": "string"}}, "required": ["x"]},
            "shared": {"$ref": "#/$defs/size"},
            "anything": {},
        });
        let names: Vec<&String> = fields.as_object().unwrap().keys().collect();
        let schema = json!({
            "type": "object", "properties": fields, "required": names,
            "additionalProperties": false,
            "$defs": {"size": {"type": "integer", "minimum": 3}},
        });
        let validator = jsonschema::validator_for(&schema).unwrap();
        let example = input(&schema);
        let wrong: Vec<String> = validator
            .iter_errors(&example)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert_eq!(wrong, [""; 0], "{example}");
    }

    #[test]
    fn a_schema_that_refers_to_itself_still_gives_an_example() {
        let schema = json!({"properties": {"inner": {"$ref": "#"}}, "required": ["inner"]});
        assert!(input(&schema)["inner"].is_object());
    }
}
