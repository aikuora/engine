//! Each way of writing a screen that can mean only one thing gives that screen, one that could mean
//! two is refused, and what the checks refuse is refused in every one of them.

use super::*;

fn asked(input: &Value) -> Result<Screen, Refused> {
    read(input, &[ticket()], &fits)
}

fn table() -> Value {
    json!({"kind": "collection", "title": "Tickets", "columns": ["id", "days"],
           "rows": [["42", 3], ["{\"a\": 1}", null]]})
}

fn own() -> Value {
    json!({"kind": "ticket", "data": {"id": "42", "more": ["a", "[1]"]}})
}

/// The ways a model may write `part`, alone on a screen.
fn ways(part: &Value) -> Vec<Value> {
    let kind = part["kind"].as_str().unwrap();
    let text = part.to_string();
    vec![
        json!({"content": [part]}),
        json!({"content": part}),
        json!({ kind: part }),
        part.clone(),
        json!({"content": [text]}),
        json!({"content": text}),
        json!({"content": format!(" [{text}]\n")}),
        json!({ kind: text }),
        json!(text),
        json!(json!({"content": [part]}).to_string()),
        json!({"title": "Today", kind: part}),
    ]
}

/// The ways a model may write `part` itself, each in a list of parts: its lists and its data as
/// text, and a component as it was asked for before or with its name twice.
fn forms(part: &Value) -> Vec<Value> {
    let mut forms = vec![part.clone()];
    for field in ["content", "columns", "rows", "data"] {
        if !part[field].is_null() {
            let mut form = part.clone();
            form[field] = json!(part[field].to_string());
            forms.push(form);
        }
    }
    if let Some(rows) = part["rows"].as_array() {
        let mut form = part.clone();
        form["rows"] = rows.iter().map(|row| json!(row.to_string())).collect();
        forms.push(form);
    }
    if !part["data"].is_null() {
        for kind in [&json!("component"), &part["kind"]] {
            let mut form = part.clone();
            form["name"] = part["kind"].clone();
            form["kind"] = kind.clone();
            forms.push(form);
        }
    }
    forms
}

#[test]
fn a_part_alone_is_shown_wherever_it_is_written() {
    let record = json!({"kind": "record", "title": "Ana", "content": [
        {"kind": "value", "label": "email", "value": "[]"}, own()]});
    let group = json!({"kind": "group", "content": [table(), {"kind": "text", "text": "{}"}]});
    for part in [table(), own(), record, group] {
        let expected = asked(&json!({"content": [part]})).unwrap();
        for way in ways(&part) {
            let mut read = asked(&way).unwrap_or_else(|why| panic!("{way}: {why:?}"));
            if way["title"] == "Today" && way.get("kind").is_none() {
                assert_eq!(read.title.take().as_deref(), Some("Today"));
            }
            assert_eq!(read, expected, "{way}");
        }
    }
    for way in [
        json!({"title": "Today", "content": table()}),
        json!({"title": "Today", "collection": table()}),
        json!({"title": "Today", "collection": table().to_string()}),
    ] {
        assert_eq!(asked(&way), shown(json!([table()])), "{way}");
    }
}

/// A thing written with its own list, as an order with its products.
fn order(content: &[Value]) -> Value {
    json!({"kind": "record", "title": "Order 7", "content": content})
}

fn datum() -> Value {
    json!({"kind": "value", "label": "supplier", "value": "Ana"})
}

#[test]
fn a_record_that_ends_in_its_table_is_a_group_of_both() {
    let text_part = json!({"kind": "text", "text": "Urgent."});
    for held in [vec![datum()], vec![datum(), text_part, own()]] {
        let whole = order(&[held.as_slice(), &[table()]].concat());
        let expected = asked(
            &json!({"content": [{"kind": "group", "title": "Order 7", "content": [
            {"kind": "record", "content": held}, table()]}]}),
        )
        .unwrap();
        let all = forms(&whole).into_iter().flat_map(|form| ways(&form));
        let mut read_ones = 0;
        for way in all {
            // A text inside another is not opened, whatever it holds.
            let Ok(mut read) = asked(&way) else { continue };
            if way["title"] == "Today" && way.get("kind").is_none() {
                assert_eq!(read.title.take().as_deref(), Some("Today"));
            }
            assert_eq!(read, expected, "{way}");
            read_ones += 1;
        }
        // Each way of the record, and those that are no text of the one whose list is.
        assert_eq!(read_ones, 11 + 5);
    }
    let beside = shown(json!([datum(), order(&[datum(), table()]), table()])).unwrap();
    assert_eq!(
        text(&beside).lines().collect::<Vec<_>>(),
        [
            "Today",
            "supplier: Ana",
            "Order 7",
            "supplier: Ana",
            "Tickets (2)",
            "1. id: 42; days: 3",
            "2. id: {\"a\": 1}; days: ",
            "Tickets (2)",
            "1. id: 42; days: 3",
            "2. id: {\"a\": 1}; days: "
        ]
    );
}

/// Interface attack 13: the parts count once the record is in its group, which is one more.
#[test]
fn a_record_with_its_table_is_refused_one_part_past_the_limit() {
    let rows = |count: usize| {
        let table = json!({"kind": "collection", "columns": ["a"], "rows": vec![[1]; count]});
        json!({"content": [order(&[datum(), table])]})
    };
    // The group, the record, its value and the table are four; each row, two.
    let most = (PARTS_MAX - 4) / 2;
    assert!(asked(&rows(most)).is_ok());
    assert!(asked(&rows(most + 1)).is_err());
}

#[test]
fn a_table_anywhere_else_in_a_record_is_refused() {
    let mut other = order(&[datum(), table()]);
    other["style"] = json!("red");
    for part in [
        order(&[table()]),
        order(&[table(), datum()]),
        order(&[datum(), table(), datum()]),
        order(&[datum(), table(), table()]),
        order(&[table(), datum(), table()]),
        order(&[datum(), order(&[datum(), table()])]),
        json!({"kind": "group", "content": [order(&[datum(), table()])]}),
        other,
    ] {
        for way in ways(&part) {
            assert!(asked(&way).is_err(), "{way}");
        }
    }
}

#[test]
fn a_component_is_shown_by_its_name_or_as_it_was_asked_for_before() {
    let data = own()["data"].clone();
    let expected = shown(json!([own()])).unwrap();
    for part in [
        json!({"kind": "component", "name": "ticket", "data": data}),
        json!({"kind": "ticket", "name": "ticket", "data": data}),
        json!({"kind": "ticket", "data": data.to_string()}),
    ] {
        assert_eq!(
            shown(json!([part.clone()])).as_ref(),
            Ok(&expected),
            "{part}"
        );
        let within = |part: &Value| shown(json!([{"kind": "record", "content": [part]}]));
        assert_eq!(within(&part), within(&own()), "{part}");
    }
    let before = json!({"kind": "component", "name": "ticket", "data": data});
    for key in ["component", "ticket"] {
        assert!(asked(&json!({ key: before })).is_ok(), "{key}");
    }
}

#[test]
fn a_list_written_as_text_is_opened_and_what_a_person_reads_is_not() {
    let expected = shown(json!([table()])).unwrap();
    let mut each = table();
    each["columns"] = json!(table()["columns"].to_string());
    each["rows"] = json!(table()["rows"].to_string());
    let mut by_row = table();
    by_row["rows"] = json!([
        table()["rows"][0].to_string(),
        table()["rows"][1].to_string()
    ]);
    for part in [each, by_row] {
        assert_eq!(
            shown(json!([part.clone()])).as_ref(),
            Ok(&expected),
            "{part}"
        );
    }

    let looks = "{\"kind\": \"text\", \"text\": \"a\"}";
    let read = asked(&json!({"title": looks, "content": [
        {"kind": "text", "text": looks},
        {"kind": "record", "title": looks, "content": [
            {"kind": "value", "label": looks, "value": looks}]},
        {"kind": "collection", "columns": [looks], "rows": [[looks]]}]}))
    .unwrap();
    assert_eq!(text(&read).matches(looks).count(), 7);
}

/// Nothing is guessed, left out or filled in, and a text inside another is not opened.
#[test]
fn what_could_mean_two_things_or_lacks_one_is_refused() {
    let data = json!({"id": "42"});
    let twice = "{\"kind\": \"value\", \"label\": \"a\", \"value\": 1, \"value\": 2}";
    let mut inside = table();
    inside["rows"] = json!(table()["rows"].to_string());
    for input in [
        json!({"collection": table(), "ticket": own()}),
        json!({"content": [own()], "collection": table()}),
        json!({"kind": "collection", "content": [table()]}),
        json!({"record": table()}),
        json!({"collection": {"columns": ["a"], "rows": [[1]]}}),
        json!({"collection": [table()]}),
        json!({"columns": ["a"], "rows": [[1]]}),
        json!({"id": "42"}),
        json!({"ticket": data}),
        json!({"content": [{"kind": "ticket", "name": "Ana", "data": data}]}),
        json!({"content": [{"kind": "component", "data": data}]}),
        json!({"content": [{"kind": "component", "name": "html", "data": data}]}),
        json!({"content": [{"kind": "ticket", "id": "42"}]}),
        json!({"content": [{"kind": "record", "name": "record", "content": [own()]}]}),
        json!({"content": [{"kind": "record", "content": own()}]}),
        json!({"content": [twice]}),
        json!({"content": twice}),
        json!({"collection": inside.to_string()}),
        json!({"text": json!({"kind": "text", "text": "a"}).to_string()}),
        json!({"title": "a", "value": json!({"kind": "value", "label": "a", "value": 1}).to_string()}),
        json!({"content": "Two."}),
        json!({"content": "[1, 2"}),
        json!(json!(table().to_string()).to_string()),
    ] {
        assert!(asked(&input).is_err(), "{input}");
    }
}

/// Interface attacks 1 and 13: a part that is refused as it is asked for is refused in every
/// other way of writing it, and no refusal says a value the model wrote.
#[test]
fn what_is_refused_is_refused_however_it_is_written() {
    let deep = (1..=DATA_LEVELS_MAX).fold(json!("a"), |held, _| json!([held]));
    let wide: Vec<String> = (0..=COLUMNS_MAX).map(|each| each.to_string()).collect();
    for part in [
        json!({"kind": "text", "text": {"call": "openUrl", "args": {"url": "secret"}}}),
        json!({"kind": "text", "text": "a", "style": "secret"}),
        json!({"kind": "value", "label": "a", "value": {"@path": "/secret"}}),
        json!({"kind": "media", "address": "https://secret.example"}),
        json!({"kind": "action", "label": "secret"}),
        json!({"kind": "ticket", "data": {"id": 1, "more": {"@call": "secret"}}}),
        json!({"kind": "ticket", "data": {"id": 1, "owner": "secret"}}),
        json!({"kind": "ticket", "data": {"id": 1, "more": deep}}),
        json!({"kind": "collection", "columns": wide, "rows": []}),
        json!({"kind": "collection", "columns": ["a"], "rows": [[{"@call": "secret"}]]}),
        json!({"kind": "collection", "columns": ["a"], "rows": vec![[1]; PARTS_MAX / 2]}),
        json!({"kind": "text", "text": "a".repeat(TEXT_MAX_CHARS + 1)}),
        json!({"kind": "group", "content": [{"kind": "group", "content": [own()]}]}),
    ] {
        let within = [
            order(&[part.clone(), table()]),
            order(&[datum(), part.clone()]),
        ];
        let parts = within.iter().chain([&part]).flat_map(forms);
        for way in parts.flat_map(|form| ways(&form)) {
            let refused = asked(&way).expect_err("it was shown");
            assert!(!refused.why.contains("secret"), "{refused:?}");
            assert!(!refused.at.contains("secret"), "{refused:?}");
        }
    }
}

/// The size counts as the model wrote it, and again once its texts are opened.
#[test]
fn a_text_neither_hides_a_screen_too_large_nor_one_too_deep() {
    let quotes = "\"".repeat(TEXT_MAX_CHARS);
    let parts = |count: usize| vec![json!({"kind": "text", "text": quotes}); count];
    let fit = INPUT_MAX_BYTES / (2 * TEXT_MAX_CHARS + 64);
    assert!(asked(&json!({"content": parts(fit)})).is_ok());
    let text = json!({"content": json!(parts(fit)).to_string()});
    assert_eq!(asked(&text).unwrap_err().at, WHOLE);

    let nested = |levels: usize| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
    for levels in [DATA_LEVELS_MAX + 1, 1_000, INPUT_MAX_BYTES / 2 - 64] {
        let data = format!("{{\"id\": 1, \"more\": {}}}", nested(levels));
        assert!(asked(&json!({"content": [{"kind": "ticket", "data": data}]})).is_err());
        assert!(asked(&json!({"content": nested(levels)})).is_err());
    }
}
