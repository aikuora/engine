//! The text form of a screen: every datum of it, with its titles and names and no word of the
//! engine's own, since a person reads it in any app that does not draw the screen; and the model
//! does in a later turn.

use serde_json::{Map, Value};

use super::{Collection, Datum, Part, Screen, Titled};

/// What a line that goes on another starts with, so no value can pass for a line of its own.
const GOES_ON: &str = "\n    ";

/// `screen` as text.
pub fn text(screen: &Screen) -> String {
    let mut lines = Vec::new();
    if let Some(title) = &screen.title {
        lines.push(one(title));
    }
    for part in &screen.parts {
        write(&mut lines, part);
    }
    lines.join("\n")
}

/// `text` with whole lines up to `limit` bytes, and how many were cut, when it is longer.
pub fn cut(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let end = text[..end].rfind('\n').unwrap_or(0);
    let left = text[end..].trim_start_matches('\n').lines().count();
    let note = format!("[cut here: {left} more lines were shown]");
    if end == 0 {
        note
    } else {
        format!("{}\n{note}", &text[..end])
    }
}

fn one(text: &str) -> String {
    let ends = [
        '\n', '\r', '\u{B}', '\u{C}', '\u{85}', '\u{2028}', '\u{2029}',
    ];
    text.replace("\r\n", "\n")
        .trim_end_matches(ends)
        .split(ends)
        .collect::<Vec<_>>()
        .join(GOES_ON)
}

/// A value as it is read: a text as written, anything else as JSON.
fn said(value: &Value) -> String {
    match value {
        Value::String(text) => one(text),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn write(lines: &mut Vec<String>, part: &Part) {
    match part {
        Part::Text(text) => lines.push(one(text)),
        Part::Value(Datum { label, value }) => {
            lines.push(format!("{}: {}", one(label), said(value)));
        }
        Part::Group(held) | Part::Record(held) => holder(lines, held),
        Part::Collection(collection) => table(lines, collection),
        Part::Component { name, data } => own(lines, name, data),
    }
}

fn holder(lines: &mut Vec<String>, held: &Titled) {
    lines.extend(held.title.as_deref().map(one));
    for part in &held.parts {
        write(lines, part);
    }
}

/// How many rows it has goes beside its title, so a table cut later still says it; one with none
/// says its columns.
fn table(lines: &mut Vec<String>, collection: &Collection) {
    let count = format!("({})", collection.rows.len());
    let title = collection.title.as_deref().map(one);
    let mut head = title.map_or(count.clone(), |title| format!("{title} {count}"));
    if collection.rows.is_empty() {
        let columns: Vec<String> = collection.columns.iter().map(|each| one(each)).collect();
        head = format!("{head}: {}", columns.join(", "));
    }
    lines.push(head);
    for (index, row) in collection.rows.iter().enumerate() {
        let cells = collection.columns.iter().zip(row);
        let cells: Vec<String> = cells
            .map(|(column, value)| format!("{}: {}", one(column), said(value)))
            .collect();
        lines.push(format!("{}. {}", index + 1, cells.join("; ")));
    }
}

fn own(lines: &mut Vec<String>, name: &str, data: &Map<String, Value>) {
    lines.push(format!("{name}:"));
    for (field, value) in data {
        lines.push(format!("{}: {}", one(field), said(value)));
    }
}
