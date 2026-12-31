//! The one form of what a model wrote with `show`: a small model writes the same screen in more
//! ways than one, and here each way that can mean only one thing becomes the form it is asked for.
//! Whatever is not known stays as it was written, for the reader to refuse: nothing is guessed, left
//! out or filled in, and no text a person would read is opened.

use std::fmt;

use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use super::{COMPONENT, Component};

/// `input` in the one form, for an agent that shows `components`.
pub fn one(input: &Value, components: &[Component]) -> Value {
    let mut form = in_place(input, components);
    if let Some(content) = form.get_mut("content") {
        *content = each(content.take(), beside_its_table);
    }
    form
}

/// `input` with each part where it goes and as it is asked for.
fn in_place(input: &Value, components: &[Component]) -> Value {
    let (whole, opened) = open(input.clone(), false, Value::is_object);
    let Value::Object(mut fields) = whole else {
        return whole;
    };
    let writer = Writer { components };
    // One part as the whole input is a screen with that part.
    if fields.contains_key("kind") {
        let part = Value::Object(fields);
        return match writer.kind(&part) {
            Some(_) => holder(writer.part(part, opened), None),
            None => part,
        };
    }
    if let Some((part, opened)) = writer.under_its_name(&fields, opened) {
        return holder(writer.part(part, opened), fields.remove("title"));
    }
    if let Some(content) = fields.remove("content") {
        let holds = |read: &Value| read.is_array() || writer.kind(read).is_some();
        let (content, opened) = open(content, opened, holds);
        // One part in place of the content is a content with that part.
        let content = match writer.kind(&content) {
            Some(_) => Value::Array(vec![writer.part(content, opened)]),
            None => writer.parts(content, opened),
        };
        fields.insert("content".to_owned(), content);
    }
    Value::Object(fields)
}

/// What holds `part` alone, and `title` if the model wrote one: a screen, or a group once it says
/// so.
fn holder(part: Value, title: Option<Value>) -> Value {
    let mut fields = Map::new();
    if let Some(title) = title {
        fields.insert("title".to_owned(), title);
    }
    fields.insert("content".to_owned(), Value::Array(vec![part]));
    Value::Object(fields)
}

/// `part`, or, when it is a record with something before its one table, which comes last, the group of
/// both: the record with the rest, and below it the table. The title goes to the group; any other field stays in the record.
fn beside_its_table(mut part: Value) -> Value {
    let is = |part: &Value, kind: &str| part.get("kind").is_some_and(|it| it == kind);
    if !is(&part, "record") {
        return part;
    }
    let Some(Value::Array(held)) = part.get_mut("content") else {
        return part;
    };
    let tables = held.iter().filter(|each| is(each, "collection")).count();
    if held.len() < 2 || tables != 1 {
        return part;
    }
    let Some(table) = held.pop_if(|last| is(last, "collection")) else {
        return part;
    };
    let title = part
        .as_object_mut()
        .and_then(|record| record.remove("title"));
    let mut group = holder(part, title);
    if let Some(Value::Array(parts)) = group.get_mut("content") {
        parts.push(table);
    }
    group["kind"] = Value::String("group".to_owned());
    group
}

/// `value`, or what its JSON text says when that is what `wanted` wants, and whether it is now
/// inside such a text, where no other is `opened`. It is asked only where no text fits.
fn open(value: Value, opened: bool, wanted: impl Fn(&Value) -> bool) -> (Value, bool) {
    if let (false, Value::String(text)) = (opened, &value)
        && text.trim_start().starts_with(['{', '['])
        && let Ok(Once(read)) = serde_json::from_str(text)
        && wanted(&read)
    {
        return (read, true);
    }
    (value, opened)
}

struct Writer<'c> {
    components: &'c [Component],
}

impl Writer<'_> {
    fn declares(&self, name: &str) -> bool {
        self.components.iter().any(|each| each.name == name)
    }

    /// The kind `part` says it is, by its component's name when it is one; none when it says no kind
    /// that can be shown, or a component's and another name beside it.
    fn kind<'v>(&self, part: &'v Value) -> Option<&'v str> {
        let kind = part.get("kind")?.as_str()?;
        let own = match (kind, part.get("name")) {
            (COMPONENT, name) => name?.as_str()?,
            (_, Some(name)) if name != kind => return None,
            _ => kind,
        };
        let engines = ["text", "value", "record", "collection", "group"].contains(&own);
        (self.declares(own) || engines && kind != COMPONENT).then_some(own)
    }

    /// The part `fields` holds under the name of its kind, when nothing but a title is beside it.
    fn under_its_name(&self, fields: &Map<String, Value>, opened: bool) -> Option<(Value, bool)> {
        let mut others = fields.iter().filter(|(key, _)| *key != "title");
        let (key, held) = others.next()?;
        if key == "content" || others.next().is_some() {
            return None;
        }
        // Under these two a text may be the very text or value to show.
        if held.is_string() && (key == "text" || key == "value") {
            return None;
        }
        let (part, opened) = open(held.clone(), opened, Value::is_object);
        let named = self.kind(&part) == Some(key) || part.get("kind").is_some_and(|it| it == key);
        (named && self.kind(&part).is_some()).then_some((part, opened))
    }

    fn parts(&self, content: Value, opened: bool) -> Value {
        each(content, |part| self.part(part, opened))
    }

    fn part(&self, value: Value, opened: bool) -> Value {
        let (part, opened) = open(value, opened, Value::is_object);
        let Some(kind) = self.kind(&part).map(str::to_owned) else {
            return part;
        };
        let Value::Object(mut fields) = part else {
            return part;
        };
        let list = |value| open(value, opened, Value::is_array);
        match kind.as_str() {
            "record" | "group" => within(&mut fields, "content", |content| {
                let (content, opened) = list(content);
                self.parts(content, opened)
            }),
            "collection" => {
                within(&mut fields, "columns", |columns| list(columns).0);
                within(&mut fields, "rows", |rows| {
                    let (rows, opened) = list(rows);
                    each(rows, |row| open(row, opened, Value::is_array).0)
                });
            }
            "text" | "value" => {}
            // A component, by its own name as its kind or beside `component`: read without `name`. Its
            // data may be a text to open, but no text inside that data is.
            _ => {
                fields.remove("name");
                fields.insert("kind".to_owned(), Value::String(kind));
                within(&mut fields, "data", |data| {
                    open(data, opened, Value::is_object).0
                });
            }
        }
        Value::Object(fields)
    }
}

/// `fields` with what `name` holds, if it is there, as `write` writes it.
fn within(fields: &mut Map<String, Value>, name: &str, write: impl FnOnce(Value) -> Value) {
    if let Some(held) = fields.get_mut(name) {
        *held = write(held.take());
    }
}

/// `list` with each of its items as `write` writes it, or as it was when it is no list.
fn each(list: Value, write: impl Fn(Value) -> Value) -> Value {
    match list {
        Value::Array(items) => Value::Array(items.into_iter().map(write).collect()),
        other => other,
    }
}

/// A JSON value in which no object says one name twice: which of the two counts is a guess.
struct Once(Value);

impl<'de> Deserialize<'de> for Once {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Reader).map(Self)
    }
}

struct Reader;

impl<'de> Visitor<'de> for Reader {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, read: bool) -> Result<Value, E> {
        Ok(read.into())
    }

    fn visit_i64<E>(self, read: i64) -> Result<Value, E> {
        Ok(read.into())
    }

    fn visit_u64<E>(self, read: u64) -> Result<Value, E> {
        Ok(read.into())
    }

    fn visit_f64<E>(self, read: f64) -> Result<Value, E> {
        Ok(read.into())
    }

    fn visit_str<E>(self, read: &str) -> Result<Value, E> {
        Ok(read.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        let mut read = Vec::new();
        while let Some(Once(item)) = items.next_element()? {
            read.push(item);
        }
        Ok(Value::Array(read))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Value, A::Error> {
        let mut read = Map::new();
        while let Some((name, Once(value))) = fields.next_entry::<String, Once>()? {
            if read.insert(name, value).is_some() {
                return Err(A::Error::custom("one name twice"));
            }
        }
        Ok(Value::Object(read))
    }
}
