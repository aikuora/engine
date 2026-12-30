//! Reading what a model wrote with `show` into a screen, or refusing it with where and why, so the
//! model can write it again.

use serde_json::{Map, Value};

use super::text::text;
use super::{
    COLUMNS_MAX, COMPONENT, Collection, Component, DATA_LEVELS_MAX, Datum, INPUT_MAX_BYTES,
    PARTS_MAX, Part, Refused, Screen, TEXT_MAX_CHARS, TITLE_MAX_CHARS, Titled,
};

/// The parts each holder takes: a record only what says one thing, a group no other group.
const IN_RECORD: [&str; 3] = ["text", "value", COMPONENT];
const IN_GROUP: [&str; 5] = ["text", "value", "record", "collection", COMPONENT];
const IN_SCREEN: [&str; 6] = ["text", "value", "record", "collection", COMPONENT, "group"];

/// The screen `input` says, showing only `components`, whose data `fits` checks against its
/// schema; loose values are gathered into records.
pub fn read(
    input: &Value,
    components: &[Component],
    fits: &impl Fn(&Component, &Value) -> Result<(), String>,
) -> Result<Screen, Refused> {
    if input.to_string().len() > INPUT_MAX_BYTES {
        return Err(Refused::new(
            "",
            format!("it has over {INPUT_MAX_BYTES} bytes; show less"),
        ));
    }
    let mut reading = Reading {
        components,
        fits,
        parts: 0,
    };
    let fields = Fields::of("", input, &["title", "content"])?;
    let mut title = fields.title()?;
    let parts = reading.parts(&fields, &IN_SCREEN)?;
    if parts.is_empty() {
        return Err(Refused::new("content", "it shows nothing"));
    }
    let parts = gathered(&mut title, parts);
    let screen = Screen { title, parts };
    if text(&screen).trim().is_empty() {
        return Err(Refused::new("content", "it says nothing"));
    }
    Ok(screen)
}

/// One object of the input: where it is, and its fields, all known.
struct Fields<'v> {
    at: &'v str,
    fields: &'v Map<String, Value>,
}

/// At most the first 64 characters of a name the model wrote, as a refusal shows and keeps it.
fn shown(name: &str) -> String {
    name.replace('\0', "\u{FFFD}").chars().take(64).collect()
}

fn joined(at: &str, name: &str) -> String {
    if at.is_empty() {
        name.to_owned()
    } else {
        format!("{at}.{name}")
    }
}

/// `text` within `limit` characters, as a text that can be kept.
fn bounded(at: &str, text: &str, limit: usize) -> Result<String, Refused> {
    if text.contains('\0') {
        return Err(Refused::new(at, "it holds a NUL character"));
    }
    if text.chars().count() > limit {
        return Err(Refused::new(at, format!("it has over {limit} characters")));
    }
    Ok(text.to_owned())
}

impl<'v> Fields<'v> {
    /// `value` as an object with no field but `known`.
    fn of(at: &'v str, value: &'v Value, known: &[&str]) -> Result<Self, Refused> {
        let Value::Object(fields) = value else {
            return Err(Refused::new(at, "it is not an object"));
        };
        if let Some(other) = fields.keys().find(|name| !known.contains(&name.as_str())) {
            return Err(Refused::new(
                at,
                format!(
                    "it has no `{}`; it takes {}",
                    shown(other),
                    known.join(", ")
                ),
            ));
        }
        Ok(Self { at, fields })
    }

    fn at(&self, name: &str) -> String {
        joined(self.at, name)
    }

    fn missing(&self, name: &str) -> Refused {
        Refused::new(self.at, format!("it lacks `{name}`"))
    }

    fn text(&self, name: &str, limit: usize) -> Result<String, Refused> {
        match self.fields.get(name) {
            Some(Value::String(text)) => bounded(&self.at(name), text, limit),
            Some(_) => Err(Refused::new(&self.at(name), "it is not a text")),
            None => Err(self.missing(name)),
        }
    }

    /// The title, which may be absent, null or empty: none then.
    fn title(&self) -> Result<Option<String>, Refused> {
        match self.fields.get("title") {
            None | Some(Value::Null) => Ok(None),
            Some(_) => {
                let title = self.text("title", TITLE_MAX_CHARS)?;
                Ok((!title.trim().is_empty()).then_some(title))
            }
        }
    }

    fn list(&self, name: &str) -> Result<&'v [Value], Refused> {
        match self.fields.get(name) {
            Some(Value::Array(items)) => Ok(items),
            Some(_) => Err(Refused::new(&self.at(name), "it is not a list")),
            None => Err(self.missing(name)),
        }
    }
}

/// A value alone: a text, a number, a yes or no, or nothing.
fn scalar(at: &str, value: &Value) -> Result<Value, Refused> {
    match value {
        Value::String(text) => bounded(at, text, TEXT_MAX_CHARS).map(Value::String),
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(value.clone()),
        Value::Array(_) | Value::Object(_) => Err(Refused::new(
            at,
            "it is not one text, number, true or false; write each datum on its own",
        )),
    }
}

fn carried_name(at: &str, name: &str) -> Result<(), Refused> {
    if name.starts_with('@') || name.contains('\0') {
        return Err(Refused::new(
            at,
            "a name in it starts with `@` or holds a NUL character",
        ));
    }
    Ok(())
}

/// Whether what holds others at `level` holds them within the levels data may have.
fn within(at: &str, level: usize) -> Result<(), Refused> {
    if level >= DATA_LEVELS_MAX {
        return Err(Refused::new(
            at,
            format!("it has over {DATA_LEVELS_MAX} levels"),
        ));
    }
    Ok(())
}

/// Whether `data` can travel in a component: few levels, bounded texts, and no name that starts
/// with `@`, which A2UI reads as an order.
fn carried(at: &str, data: &Value, level: usize) -> Result<(), Refused> {
    match data {
        Value::String(text) => bounded(at, text, TEXT_MAX_CHARS).map(drop),
        Value::Array(items) => items.iter().enumerate().try_for_each(|(index, item)| {
            within(at, level)?;
            carried(&format!("{at}[{index}]"), item, level + 1)
        }),
        Value::Object(fields) => fields.iter().try_for_each(|(name, item)| {
            within(at, level)?;
            carried_name(at, name)?;
            carried(&joined(at, &shown(name)), item, level + 1)
        }),
        _ => Ok(()),
    }
}

/// A screen as it is read: what it may show, and how many parts were read so far.
struct Reading<'c, F> {
    components: &'c [Component],
    fits: &'c F,
    parts: usize,
}

impl<F: Fn(&Component, &Value) -> Result<(), String>> Reading<'_, F> {
    fn count(&mut self, at: &str, more: usize) -> Result<(), Refused> {
        self.parts = self.parts.saturating_add(more);
        if self.parts > PARTS_MAX {
            return Err(Refused::new(
                at,
                format!("the screen passes {PARTS_MAX} parts here; show less"),
            ));
        }
        Ok(())
    }

    /// The `content` of `fields`, each part of a kind `taken` names.
    fn parts(&mut self, fields: &Fields<'_>, taken: &[&str]) -> Result<Vec<Part>, Refused> {
        let at = fields.at("content");
        fields
            .list("content")?
            .iter()
            .enumerate()
            .map(|(index, part)| self.part(&format!("{at}[{index}]"), part, taken))
            .collect()
    }

    fn part(&mut self, at: &str, value: &Value, taken: &[&str]) -> Result<Part, Refused> {
        self.count(at, 1)?;
        let kind = value.get("kind").and_then(Value::as_str).unwrap_or("");
        if !taken.contains(&kind) {
            return Err(Refused::new(
                at,
                format!("its `kind` is not one of {}", taken.join(", ")),
            ));
        }
        match kind {
            "text" => Fields::of(at, value, &["kind", "text"])?
                .text("text", TEXT_MAX_CHARS)
                .map(Part::Text),
            "value" => datum(at, value).map(Part::Value),
            "record" => self.titled(at, value, &IN_RECORD).map(Part::Record),
            "group" => self.group(at, value).map(Part::Group),
            "collection" => self.collection(at, value).map(Part::Collection),
            _ => self.component(at, value),
        }
    }

    fn titled(&mut self, at: &str, value: &Value, taken: &[&str]) -> Result<Titled, Refused> {
        let fields = Fields::of(at, value, &["kind", "title", "content"])?;
        let title = fields.title()?;
        let parts = self.parts(&fields, taken)?;
        if parts.is_empty() {
            return Err(Refused::new(&fields.at("content"), "it holds nothing"));
        }
        Ok(Titled { title, parts })
    }

    fn group(&mut self, at: &str, value: &Value) -> Result<Titled, Refused> {
        let Titled { mut title, parts } = self.titled(at, value, &IN_GROUP)?;
        let parts = gathered(&mut title, parts);
        Ok(Titled { title, parts })
    }

    fn collection(&mut self, at: &str, value: &Value) -> Result<Collection, Refused> {
        let fields = Fields::of(at, value, &["kind", "title", "columns", "rows"])?;
        let columns = columns(&fields)?;
        let mut rows = Vec::new();
        for (index, row) in fields.list("rows")?.iter().enumerate() {
            let at = format!("{}[{index}]", fields.at("rows"));
            self.count(&at, 1 + columns.len())?;
            rows.push(cells(&at, row, columns.len())?);
        }
        Ok(Collection {
            title: fields.title()?,
            columns,
            rows,
        })
    }

    fn component(&self, at: &str, value: &Value) -> Result<Part, Refused> {
        let fields = Fields::of(at, value, &["kind", "name", "data"])?;
        let name = fields.text("name", TITLE_MAX_CHARS)?;
        let Some(declared) = self.components.iter().find(|each| each.name == name) else {
            let names: Vec<&str> = self
                .components
                .iter()
                .map(|each| each.name.as_str())
                .collect();
            let why = if names.is_empty() {
                "this agent has no component".to_owned()
            } else {
                format!("it is not one of {}", names.join(", "))
            };
            return Err(Refused::new(&fields.at("name"), why));
        };
        let at = fields.at("data");
        let Some(data) = fields.fields.get("data") else {
            return Err(fields.missing("data"));
        };
        carried(&at, data, 0)?;
        (self.fits)(declared, data).map_err(|why| {
            Refused::new(
                &at,
                format!(
                    "{why}; a datum the component does not declare can only be shown beside it"
                ),
            )
        })?;
        match data {
            Value::Object(data) => Ok(Part::Component {
                name,
                data: data.clone(),
            }),
            _ => Err(Refused::new(&at, "it is not an object")),
        }
    }
}

fn datum(at: &str, value: &Value) -> Result<Datum, Refused> {
    let fields = Fields::of(at, value, &["kind", "label", "value"])?;
    let Some(value) = fields.fields.get("value") else {
        return Err(fields.missing("value"));
    };
    Ok(Datum {
        label: named(&fields.at("label"), fields.text("label", TITLE_MAX_CHARS)?)?,
        value: scalar(&fields.at("value"), value)?,
    })
}

/// `label`, unless it says nothing.
fn named(at: &str, label: String) -> Result<String, Refused> {
    if label.trim().is_empty() {
        return Err(Refused::new(at, "it is empty"));
    }
    Ok(label)
}

/// A collection's columns: at least one, each named once.
fn columns(fields: &Fields<'_>) -> Result<Vec<String>, Refused> {
    let at = fields.at("columns");
    let written = fields.list("columns")?;
    if written.is_empty() || written.len() > COLUMNS_MAX {
        return Err(Refused::new(
            &at,
            format!("it has {} columns, not 1 to {COLUMNS_MAX}", written.len()),
        ));
    }
    let mut columns = Vec::with_capacity(written.len());
    for (index, column) in written.iter().enumerate() {
        let at = format!("{at}[{index}]");
        let Value::String(column) = column else {
            return Err(Refused::new(&at, "it is not a text"));
        };
        let column = named(&at, bounded(&at, column, TITLE_MAX_CHARS)?)?;
        if columns.contains(&column) {
            return Err(Refused::new(&at, "another column has the same name"));
        }
        columns.push(column);
    }
    Ok(columns)
}

fn cells(at: &str, row: &Value, columns: usize) -> Result<Vec<Value>, Refused> {
    let Value::Array(cells) = row else {
        return Err(Refused::new(at, "it is not a list of values"));
    };
    if cells.len() != columns {
        return Err(Refused::new(
            at,
            format!("it has {} values for {columns} columns", cells.len()),
        ));
    }
    cells
        .iter()
        .enumerate()
        .map(|(index, cell)| scalar(&format!("{at}[{index}]"), cell))
        .collect()
}

/// `parts` with each unbroken run of values as one record. When the run is all there is, the
/// record takes `title`, which leaves its holder.
fn gathered(title: &mut Option<String>, parts: Vec<Part>) -> Vec<Part> {
    let whole = parts.iter().all(|part| matches!(part, Part::Value(_)));
    if whole {
        return vec![Part::Record(Titled {
            title: title.take(),
            parts,
        })];
    }
    let mut held: Vec<Part> = Vec::with_capacity(parts.len());
    let mut open = false;
    for part in parts {
        let loose = matches!(part, Part::Value(_));
        match held.last_mut() {
            Some(Part::Record(record)) if loose && open => record.parts.push(part),
            _ if loose => held.push(Part::Record(Titled {
                title: None,
                parts: vec![part],
            })),
            _ => held.push(part),
        }
        open = loose;
    }
    held
}
