use std::time::{Duration, Instant};

use super::*;

/// A component whose data has the field `field`, of `schema`.
fn component(schema: &Value) -> Component {
    let data = json!({
        "type": "object",
        "properties": {"field": schema},
        "required": ["field"],
        "additionalProperties": false
    });
    Component {
        name: "ticket".to_owned(),
        description: "One support ticket.".to_owned(),
        data: data.as_object().unwrap().clone(),
    }
}

fn fits(schema: &Value, value: &Value) -> Result<(), String> {
    SchemaCheck::default().fits(&component(schema), &json!({"field": value}))
}

#[test]
fn data_fits_only_what_its_schema_says_and_a_refusal_never_has_the_value() {
    let status = json!({"enum": ["open", "closed"]});
    assert_eq!(fits(&status, &json!("open")), Ok(()));
    for (schema, value, named) in [
        (status, json!("a secret"), "`/field`"),
        (json!({"type": "integer"}), json!("a secret"), "integer"),
        (
            json!({"type": "string", "maxLength": 3}),
            json!("a secret"),
            "3",
        ),
        (
            json!({"type": "string", "pattern": "^T"}),
            json!("a secret"),
            "^T",
        ),
    ] {
        let why = fits(&schema, &value).unwrap_err();
        assert!(
            why.contains(named) && !why.contains("a secret"),
            "{schema}: {why}"
        );
    }
    let check = SchemaCheck::default();
    let ticket = component(&json!({}));
    let more = json!({"field": 1, "days": "a secret"});
    let why = check.fits(&ticket, &more).unwrap_err();
    assert!(why.contains("days") && !why.contains("a secret"), "{why}");
    let why = check.fits(&ticket, &json!({})).unwrap_err();
    assert!(why.contains("field"), "{why}");
}

#[test]
fn each_format_that_may_go_without_a_pattern_is_checked() {
    for format in crate::trees::FORMATS {
        let schema = json!({"type": "string", "format": format});
        assert!(
            fits(&schema, &json!("not one of these")).is_err(),
            "{format}"
        );
    }
    let address = json!({"type": "string", "format": "uri"});
    assert_eq!(fits(&address, &json!("https://shop.example/42")), Ok(()));
}

/// Interface attack 15: a pattern made to be slow, and one that looks elsewhere in its text.
#[test]
fn a_pattern_that_cannot_run_in_bounded_time_is_refused() {
    for pattern in ["(?=a)b", r"(a)\1", "(?:a{1000}){1000}", "("] {
        let schema = component(&json!({"pattern": pattern})).data;
        assert!(check_schema(&schema).is_err(), "{pattern}");
    }
}

/// The slowest patterns found, sixteen of them, over as much text as a screen carries: far under
/// the seconds another engine took with one.
#[test]
fn the_slowest_patterns_that_are_accepted_end_in_their_time() {
    let widest = |make: &dyn Fn(usize) -> String| {
        let fitting = |count: &usize| {
            let schema = component(&json!({"pattern": make(*count)})).data;
            check_schema(&schema).is_ok()
        };
        (1..12).map(|power| 1 << power).take_while(fitting).last()
    };
    let makers: [&dyn Fn(usize) -> String; 3] = [
        &|count| format!("^(?:a?){{{count}}}$"),
        &|count| format!("(?:a|b)*a(?:a|b){{{count}}}$"),
        &|count| format!("^(?:.*a){{{count}}}c$"),
    ];
    for make in makers {
        let pattern = make(widest(make).unwrap());
        let sixteen: Vec<Value> = (0..16)
            .map(|each| json!({"pattern": format!("{pattern}|N{each}")}))
            .collect();
        let ticket = component(&json!({"items": {"allOf": sixteen}}));
        let data = json!({"field": vec!["ab".repeat(4_900); 12]});
        let start = Instant::now();
        assert!(SchemaCheck::default().fits(&ticket, &data).is_err());
        assert!(start.elapsed() < Duration::from_secs(5), "{pattern}");
    }
}

#[test]
fn a_schema_opens_no_file_and_no_address() {
    for place in ["file:///etc/hosts", "https://shop.example/schema.json"] {
        let schema = component(&json!({"$ref": place})).data;
        assert!(check_schema(&schema).is_err(), "{place}");
    }
}

/// Interface attack 15: a small schema whose every rule fails for every item of a long list, inside
/// a choice, where the library would keep an error for each.
#[test]
fn a_schema_that_fails_everywhere_takes_neither_time_nor_memory_without_end() {
    let rules = vec![json!({"type": "null"}); 900];
    let items = json!({"type": "array", "items": {"type": "integer", "allOf": rules}});
    let data = json!({"field": vec![1; 65_000]});
    for keyword in ["anyOf", "oneOf"] {
        let ticket = component(&json!({keyword: [items]}));
        let start = Instant::now();
        let why = SchemaCheck::default().fits(&ticket, &data).unwrap_err();
        assert_eq!(why, "`/field`: it is none of the forms its schema gives");
        assert!(start.elapsed() < Duration::from_secs(5), "{keyword}");
    }
    let why = fits(
        &json!({"type": "array", "anyOf": [{"items": {"type": "null"}}]}),
        &json!("a"),
    );
    assert!(
        why.unwrap_err().contains("array"),
        "a plain rule is still named"
    );
}

#[test]
fn what_is_wrong_inside_an_optional_object_is_named() {
    let customer = json!({"anyOf": [
        {"type": "object", "properties": {"id": {"type": "string"}}, "additionalProperties": false},
        {"type": "null"}
    ]});
    assert_eq!(fits(&customer, &Value::Null), Ok(()));
    assert_eq!(fits(&customer, &json!({"id": "a"})), Ok(()));
    let why = fits(&customer, &json!({"id": "a", "days": "a secret"})).unwrap_err();
    assert!(why.contains("`/field`") && why.contains("days"), "{why}");
    assert!(!why.contains("a secret"), "{why}");
    let why = fits(&customer, &json!({"id": 1})).unwrap_err();
    assert!(why.contains("`/field/id`"), "{why}");
}
