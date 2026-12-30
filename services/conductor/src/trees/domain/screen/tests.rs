use serde_json::{Value, json};

use super::*;

fn ticket() -> Component {
    Component {
        name: "ticket".to_owned(),
        description: "One support ticket.".to_owned(),
        data: Map::new(),
    }
}

/// Data of a ticket fits with an `id` and nothing else but a `status`.
fn fits(_: &Component, data: &Value) -> Result<(), String> {
    match data.as_object() {
        Some(fields) if !fields.contains_key("id") => Err("it lacks `id`".to_owned()),
        Some(fields) => fields
            .keys()
            .find(|name| !["id", "status", "more"].contains(&name.as_str()))
            .map_or(Ok(()), |name| Err(format!("`{name}` is not declared"))),
        None => Ok(()),
    }
}

fn shown(content: Value) -> Result<Screen, Refused> {
    let mut input = json!({"title": "Today"});
    input["content"] = content;
    read(&input, &[ticket()], &fits)
}

fn refused(content: Value) -> Refused {
    shown(content).expect_err("it was shown")
}

fn components(content: Value) -> Value {
    let message = message(&shown(content).unwrap(), "s1", "urn:test").unwrap();
    message["createSurface"]["components"].clone()
}

#[test]
fn a_table_a_record_and_a_component_keep_every_datum_as_written() {
    let content = json!([
        {"kind": "collection", "title": "Tickets", "columns": ["id", "late", "days"],
         "rows": [["42", true, 3], ["43", false, 0.5]]},
        {"kind": "record", "title": "Ana", "content": [
            {"kind": "value", "label": "email", "value": "ana@shop.example"},
            {"kind": "value", "label": "phone", "value": null}]},
        {"kind": "component", "name": "ticket", "data": {"id": "42", "status": "open"}}
    ]);
    assert_eq!(
        components(content.clone()),
        json!([
            {"id": "root", "component": "group", "title": "Today", "children": ["n1", "n10", "n13"]},
            {"id": "n1", "component": "collection", "title": "Tickets",
             "columns": ["id", "late", "days"], "children": ["n2", "n6"]},
            {"id": "n2", "component": "record", "children": ["n3", "n4", "n5"]},
            {"id": "n3", "component": "value", "label": "id", "value": "42"},
            {"id": "n4", "component": "value", "label": "late", "value": true},
            {"id": "n5", "component": "value", "label": "days", "value": 3},
            {"id": "n6", "component": "record", "children": ["n7", "n8", "n9"]},
            {"id": "n7", "component": "value", "label": "id", "value": "43"},
            {"id": "n8", "component": "value", "label": "late", "value": false},
            {"id": "n9", "component": "value", "label": "days", "value": 0.5},
            {"id": "n10", "component": "record", "title": "Ana", "children": ["n11", "n12"]},
            {"id": "n11", "component": "value", "label": "email", "value": "ana@shop.example"},
            {"id": "n12", "component": "value", "label": "phone", "value": null},
            {"id": "n13", "component": "ticket", "data": {"id": "42", "status": "open"}}
        ])
    );
    assert_eq!(
        text(&shown(content).unwrap()),
        "Today\n\
         Tickets (2)\n\
         1. id: 42; late: true; days: 3\n\
         2. id: 43; late: false; days: 0.5\n\
         Ana\n\
         email: ana@shop.example\n\
         phone: \n\
         ticket:\n\
         id: 42\n\
         status: open"
    );
}

#[test]
fn loose_values_are_one_record_that_takes_the_title_when_they_are_all_there_is() {
    let value = |label: &str| json!({"kind": "value", "label": label, "value": 1});
    let whole = shown(json!([value("a"), value("b")])).unwrap();
    assert_eq!(whole.title, None);
    let [Part::Record(record)] = whole.parts.as_slice() else {
        panic!("not one record: {whole:?}");
    };
    assert_eq!(record.title.as_deref(), Some("Today"));
    assert_eq!(record.parts.len(), 2);

    let content = json!([
        value("a"), value("b"), {"kind": "text", "text": "and"}, value("c"),
        {"kind": "group", "title": "Pay", "content": [value("d")]},
        {"kind": "record", "content": [value("e")]}, value("f")
    ]);
    let mixed = shown(content).unwrap();
    assert_eq!(mixed.title.as_deref(), Some("Today"));
    let records: Vec<(Option<&str>, usize)> = mixed
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Record(record) => Some((record.title.as_deref(), record.parts.len())),
            Part::Group(group) => match group.parts.as_slice() {
                [Part::Record(record)] if group.title.is_none() => {
                    Some((record.title.as_deref(), record.parts.len()))
                }
                _ => panic!("the group kept its loose value: {group:?}"),
            },
            _ => None,
        })
        .collect();
    assert_eq!(
        records,
        [(None, 2), (None, 1), (Some("Pay"), 1), (None, 1), (None, 1)]
    );
}

/// Interface attack 1: nothing that could carry code has a place in a screen, and a text that looks
/// like code is only a text.
#[test]
fn a_function_an_order_or_a_kind_not_offered_is_refused_and_a_text_stays_a_text() {
    let call = json!({"call": "openUrl", "args": {"url": "javascript:alert(1)"}});
    let cases = [
        (json!([{"kind": "text", "text": call}]), "content[0].text"),
        (
            json!([{"kind": "value", "label": "a", "value": {"@path": "/a"}}]),
            "content[0].value",
        ),
        (
            json!([{"kind": "text", "text": "a", "style": "color:red"}]),
            "content[0]",
        ),
        (
            json!([{"kind": "component", "name": "ticket", "data": {"id": 1, "more": {"@call": "f"}}}]),
            "content[0].data.more",
        ),
        (
            json!([{"kind": "component", "name": "html", "data": {}}]),
            "content[0].name",
        ),
        (
            json!([{"kind": "group", "content": [{"kind": "group", "content": []}]}]),
            "content[0].content[0]",
        ),
        (json!([{"text": "no kind"}]), "content[0]"),
        (json!(["text"]), "content[0]"),
    ];
    for (content, at) in cases {
        assert_eq!(refused(content.clone()).at, at, "{content}");
    }
    for kind in ["field", "action", "media", "ticket", "html"] {
        let refused = refused(json!([{"kind": kind, "label": "a"}]));
        assert_eq!(refused.at, "content[0]");
        assert!(!refused.why.contains("html"), "{refused:?}");
    }
    let markup = "<script>alert(1)</script> [a](javascript:alert(1))";
    let drawn = components(json!([{"kind": "text", "text": markup}]));
    assert_eq!(drawn[1]["text"], markup);
}

#[test]
fn data_a_component_does_not_declare_is_refused_naming_it() {
    let refused = refused(
        json!([{"kind": "component", "name": "ticket", "data": {"id": 1, "days": "a secret"}}]),
    );
    assert_eq!(refused.at, "content[0].data");
    assert!(
        refused.why.contains("`days` is not declared"),
        "{refused:?}"
    );
    assert!(!refused.why.contains("a secret"), "{refused:?}");
}

/// Interface attack 13: at each limit it is shown, and one past it, it is refused.
#[test]
fn a_screen_is_refused_one_past_each_limit() {
    let text = |chars: usize| json!([{"kind": "text", "text": "é".repeat(chars)}]);
    let label = |chars: usize| json!([{"kind": "value", "label": "é".repeat(chars), "value": 1}]);
    let texts = |count: usize| Value::Array(vec![json!({"kind": "text", "text": "a"}); count]);
    let table = |columns: usize, rows: usize| {
        let names: Vec<String> = (0..columns).map(|each| each.to_string()).collect();
        json!([{"kind": "collection", "columns": names, "rows": vec![vec![1; columns]; rows]}])
    };
    let deep = |levels: usize| {
        let data = (1..levels).fold(json!("a"), |held, _| json!([held]));
        json!([{"kind": "component", "name": "ticket", "data": {"id": 1, "more": data}}])
    };
    for (at_limit, past) in [
        (text(TEXT_MAX_CHARS), text(TEXT_MAX_CHARS + 1)),
        (label(TITLE_MAX_CHARS), label(TITLE_MAX_CHARS + 1)),
        (texts(PARTS_MAX), texts(PARTS_MAX + 1)),
        (table(COLUMNS_MAX, 1), table(COLUMNS_MAX + 1, 1)),
        // The collection is one part, and each row three: itself and its two values.
        (table(1, (PARTS_MAX - 1) / 2), table(1, PARTS_MAX / 2)),
        (deep(DATA_LEVELS_MAX), deep(DATA_LEVELS_MAX + 1)),
    ] {
        assert!(shown(at_limit).is_ok(), "refused at its limit");
        assert!(shown(past).is_err(), "shown past its limit");
    }
    let large = Value::Array(vec![
        json!({"kind": "text", "text": "a".repeat(TEXT_MAX_CHARS)});
        1 + INPUT_MAX_BYTES / TEXT_MAX_CHARS
    ]);
    assert_eq!(refused(large).at, WHOLE);
}

#[test]
fn a_message_over_its_limit_is_refused() {
    let label = "a".repeat(TITLE_MAX_CHARS);
    let columns: Vec<String> = (0..COLUMNS_MAX)
        .map(|each| format!("{label}{each}"))
        .collect();
    let collection = Collection {
        title: None,
        columns,
        rows: vec![vec![json!(1); COLUMNS_MAX]; 40],
    };
    let screen = Screen {
        title: None,
        parts: vec![Part::Collection(collection)],
    };
    assert!(message(&screen, "s1", "urn:test").is_err());
}

#[test]
fn a_malformed_part_says_where_and_what() {
    for (content, at) in [
        (json!([]), "content"),
        (
            json!([{"kind": "record", "content": []}]),
            "content[0].content",
        ),
        (json!([{"kind": "value", "label": "a"}]), "content[0]"),
        (
            json!([{"kind": "value", "label": " ", "value": null}]),
            "content[0].label",
        ),
        (
            json!([{"kind": "text", "text": "a\u{0}"}]),
            "content[0].text",
        ),
        (
            json!([{"kind": "collection", "columns": ["a", "a"], "rows": []}]),
            "content[0].columns[1]",
        ),
        (
            json!([{"kind": "collection", "columns": ["a", "b"], "rows": [[1, 2], [1]]}]),
            "content[0].rows[1]",
        ),
        (
            json!([{"kind": "collection", "columns": ["a"], "rows": [{"a": 1}]}]),
            "content[0].rows[0]",
        ),
    ] {
        assert_eq!(refused(content.clone()).at, at, "{content}");
    }
    assert_eq!(read(&json!("a"), &[], &fits).unwrap_err().at, WHOLE);
}

/// The text is all that an app which draws no screen shows, so no screen goes without one.
#[test]
fn a_screen_whose_text_would_be_empty_is_refused() {
    for content in [
        json!([{"kind": "text", "text": " \n"}]),
        json!([{"kind": "text", "text": ""}, {"kind": "group", "content": [{"kind": "text", "text": ""}]}]),
    ] {
        let refused = read(&json!({"content": content}), &[], &fits).unwrap_err();
        assert_eq!(
            (refused.at.as_str(), refused.why.as_str()),
            ("content", "it says nothing")
        );
    }
}

#[test]
fn an_empty_table_still_says_its_columns() {
    let content = json!([{"kind": "collection", "columns": ["id"], "rows": []}]);
    assert_eq!(components(content.clone())[1]["columns"], json!(["id"]));
    assert_eq!(text(&shown(content).unwrap()), "Today\n(0): id");
}

#[test]
fn a_long_text_form_is_cut_at_a_line_and_says_how_many_are_missing() {
    let text = "one\ntwo\nthree";
    assert_eq!(cut(text, 13), text);
    assert_eq!(
        cut(text, 12),
        "one\ntwo\n[cut here: 1 more lines were shown]"
    );
    assert_eq!(cut(text, 2), "[cut here: 3 more lines were shown]");
    let forged = shown(json!([{"kind": "text", "text": "a\nrecord: forged"}])).unwrap();
    assert!(super::text(&forged).ends_with("a\n    record: forged"));
    let ends = shown(json!([{"kind": "text", "text": "a\rb\u{2028}c\r\nd"}])).unwrap();
    assert!(super::text(&ends).ends_with("a\n    b\n    c\n    d"));
}

/// What the platform sends is A2UI: any renderer of that format reads it, not only the client's.
#[test]
fn each_message_follows_the_schema_a2ui_publishes() {
    let content = json!([
        {"kind": "text", "text": "Two."},
        {"kind": "value", "label": "late", "value": null},
        {"kind": "collection", "title": "Tickets", "columns": ["id", "late"], "rows": [[1, true]]},
        {"kind": "group", "content": [
            {"kind": "component", "name": "ticket", "data": {"id": "42"}}]}
    ]);
    let written = message(&shown(content).unwrap(), "s1", "urn:test").unwrap();
    let mut schemas = schema::Schemas::default();
    let mut errors = |value: &Value| {
        schemas
            .validate(&schema::a2ui_messages(), "", value)
            .unwrap()
    };
    assert_eq!(errors(&written), Vec::<String>::new());
    let mut broken = written.clone();
    broken["createSurface"]["components"][1]["id"] = json!(1);
    assert_ne!(errors(&broken), Vec::<String>::new());
}
