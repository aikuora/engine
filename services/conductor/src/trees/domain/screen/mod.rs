//! A screen: what a model shows a person with `show`, made only of texts, values, records,
//! collections, groups and the components its agent declares. What the model wrote is read into
//! these types, which have no place for code, an address or an action, and is refused past fixed
//! limits; the A2UI message an app draws and the text form are written from them, never copied.

mod message;
mod one;
mod read;
mod text;

pub use message::message;
pub use read::read;
pub use text::{cut, text};

use serde_json::{Map, Value};

/// The tool a model shows a screen with.
pub const SHOW: &str = "show";

/// The formats of a component's data that are checked; any other needs a pattern beside it.
pub const FORMATS: [&str; 10] = [
    "date",
    "date-time",
    "duration",
    "email",
    "hostname",
    "ipv4",
    "ipv6",
    "time",
    "uri",
    "uuid",
];

/// The kinds a part may be, which no component may be named after: those a model may show today,
/// then those it may not yet.
pub const KINDS: [&str; 8] = [
    "text",
    "value",
    "group",
    "record",
    "collection",
    "field",
    "action",
    "media",
];
/// The kind a part of the builder's own said it was, with its name beside it, before its name was its
/// kind: a model may still write it so.
pub const COMPONENT: &str = "component";

/// The largest input of `show`, in bytes of compact JSON.
pub const INPUT_MAX_BYTES: usize = 128 * 1024;
/// The largest A2UI message, in bytes of compact JSON.
pub const MESSAGE_MAX_BYTES: usize = 512 * 1024;
/// The most parts of a screen, each value and each record of a collection among them.
pub const PARTS_MAX: usize = 2000;
/// The longest text or value, in characters.
pub const TEXT_MAX_CHARS: usize = 10_000;
/// The longest title, label or column, in characters.
pub const TITLE_MAX_CHARS: usize = 200;
/// The most columns of a collection.
pub const COLUMNS_MAX: usize = 64;
/// The most levels of a component's data.
pub const DATA_LEVELS_MAX: usize = 8;

/// A component an agent may show: its name, what it is for, and its data's JSON Schema.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub name: String,
    pub description: String,
    pub data: Map<String, Value>,
}

/// What a model shows, as it was checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub title: Option<String>,
    pub parts: Vec<Part>,
}

/// One part of a screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    Value(Datum),
    Group(Titled),
    Record(Titled),
    Collection(Collection),
    Component {
        name: String,
        data: Map<String, Value>,
    },
}

/// One datum with its name; its value is a text, a number, a yes or no, or nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Datum {
    pub label: String,
    pub value: Value,
}

/// A group's or a record's title and parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Titled {
    pub title: Option<String>,
    pub parts: Vec<Part>,
}

/// Many things of one class: each row has one value for each column.
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    pub title: Option<String>,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

/// Why a screen is refused: where, as a path of the one form of what the model wrote, and what is
/// wrong there, never with a value it wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub at: String,
    pub why: String,
}

/// Where the whole input is refused.
pub const WHOLE: &str = "the screen";

impl Refused {
    pub fn new(at: &str, why: impl Into<String>) -> Self {
        Self {
            at: if at.is_empty() { WHOLE } else { at }.to_owned(),
            why: why.into(),
        }
    }
}

#[cfg(test)]
mod tests;
