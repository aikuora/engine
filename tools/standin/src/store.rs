//! What the external system holds and what it received, in memory, for the life of the process
//! and within fixed limits, the oldest leaving first.

use std::collections::VecDeque;

use serde::Serialize;
use serde_json::{Map, Value, json};

/// The largest body it takes and the largest item it keeps, in bytes: the most `egress` reads of
/// an answer, so an item it keeps can be read back through it.
pub const ITEM_MAX_BYTES: usize = 64 * 1024;

/// The most items it holds.
const ITEMS_MAX: usize = 1_000;

/// The most requests it keeps.
const RECEIVED_MAX: usize = 1_000;

/// A request as received, without its headers.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Received {
    /// Its method, such as `POST`.
    pub method: String,
    /// Its path, with the query when it has one.
    pub path: String,
    /// Its body: JSON as JSON, any other as text, `null` for none.
    pub body: Value,
}

/// Why a request is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The path names an item it does not hold.
    NoItem,
    /// The body is not a JSON object.
    NotAnObject,
    /// The item would be over its limit.
    TooLarge,
    /// A method it does not answer.
    Method,
}

/// An item, at the path of the list it was posted to.
struct Item {
    list: String,
    id: u64,
    fields: Map<String, Value>,
}

impl Item {
    fn value(&self) -> Value {
        Value::Object(self.fields.clone())
    }
}

/// Everything it keeps.
#[derive(Default)]
pub struct Store {
    items: VecDeque<Item>,
    received: VecDeque<Received>,
    last_id: u64,
}

impl Store {
    /// Keeps `request`, letting go of the oldest when it holds the most it keeps.
    pub fn receive(&mut self, request: Received) {
        if self.received.len() == RECEIVED_MAX {
            self.received.pop_front();
        }
        self.received.push_back(request);
    }

    /// The requests it keeps, oldest first.
    pub fn received(&self) -> Vec<Received> {
        self.received.iter().cloned().collect()
    }

    /// The item at `path`, or else the list of the items posted to it, oldest first. A path nothing
    /// was posted to holds an empty list, unless it can only be an item's: one below a list that
    /// has items, or one that ends in a number, as every id here does.
    pub fn held(&self, path: &str) -> Result<Value, Refused> {
        if let Ok(index) = self.find(path) {
            return Ok(self.items[index].value());
        }
        let path = list(path);
        let within: Vec<Value> = self.in_list(path).map(Item::value).collect();
        let of_an_item = path.rsplit_once('/').is_some_and(|(list, id)| {
            // An item posted to the root says nothing of the lists beside it.
            let beside_items = !list.is_empty() && self.in_list(list).next().is_some();
            id.parse::<u64>().is_ok() || beside_items
        });
        if within.is_empty() && of_an_item {
            return Err(Refused::NoItem);
        }
        Ok(Value::Array(within))
    }

    /// Adds an item of `fields` to the list at `path`, with an id of its own in place of any the
    /// fields give, letting go of the oldest when it holds the most it keeps.
    pub fn add(&mut self, path: &str, fields: Map<String, Value>) -> Result<Value, Refused> {
        let id = self.last_id + 1;
        let fields = bounded(fields, id)?;
        self.last_id = id;
        if self.items.len() == ITEMS_MAX {
            self.items.pop_front();
        }
        let item = Item {
            list: list(path).to_owned(),
            id,
            fields,
        };
        let value = item.value();
        self.items.push_back(item);
        Ok(value)
    }

    /// Puts `fields` in place of all the item at `path` holds but its id.
    pub fn replace(&mut self, path: &str, fields: Map<String, Value>) -> Result<Value, Refused> {
        let index = self.find(path)?;
        let item = &mut self.items[index];
        item.fields = bounded(fields, item.id)?;
        Ok(item.value())
    }

    /// Sets each of `fields` in the item at `path`, and leaves its others as they are.
    pub fn change(&mut self, path: &str, fields: Map<String, Value>) -> Result<Value, Refused> {
        let index = self.find(path)?;
        let mut changed = self.items[index].fields.clone();
        changed.extend(fields);
        self.replace(path, changed)
    }

    /// Takes the item at `path` out, and gives what it held.
    pub fn remove(&mut self, path: &str) -> Result<Value, Refused> {
        let index = self.find(path)?;
        let item = self.items.remove(index).ok_or(Refused::NoItem)?;
        Ok(item.value())
    }

    /// Where the item at `path` is: its list's path, then its id.
    fn find(&self, path: &str) -> Result<usize, Refused> {
        let (list, id) = list(path).rsplit_once('/').ok_or(Refused::NoItem)?;
        let mut items = self.items.iter();
        items
            .position(|item| item.list == list && item.id.to_string() == id)
            .ok_or(Refused::NoItem)
    }

    fn in_list<'a>(&'a self, list: &'a str) -> impl Iterator<Item = &'a Item> {
        self.items.iter().filter(move |item| item.list == list)
    }
}

/// The path a list is kept under, the same with and without a final `/`.
fn list(path: &str) -> &str {
    path.trim_end_matches('/')
}

/// `fields` with the id `id`, when they are within an item's limit.
fn bounded(mut fields: Map<String, Value>, id: u64) -> Result<Map<String, Value>, Refused> {
    fields.insert("id".to_owned(), json!(id));
    let bytes = serde_json::to_vec(&fields).map_err(|_| Refused::NotAnObject)?;
    if bytes.len() > ITEM_MAX_BYTES {
        return Err(Refused::TooLarge);
    }
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{ITEM_MAX_BYTES, ITEMS_MAX, RECEIVED_MAX, Received, Refused, Store};

    fn fields(value: Value) -> Map<String, Value> {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_path_holds_what_was_posted_to_it_and_an_unknown_item_is_refused() {
        let mut store = Store::default();
        assert_eq!(store.held("/leads"), Ok(json!([])));
        assert_eq!(store.held("/leads/1"), Err(Refused::NoItem));
        let kept = store.add("/leads", fields(json!({"name": "Ada", "id": "x"})));
        let lead = json!({"id": 1, "name": "Ada"});
        assert_eq!(kept, Ok(lead.clone()));
        assert_eq!(store.held("/leads/"), Ok(json!([lead])));
        assert_eq!(store.held("/leads/1"), Ok(lead));
        assert_eq!(store.held("/leads/ada"), Err(Refused::NoItem));
        assert_eq!(store.held("/leads/1/calls"), Ok(json!([])));
        assert_eq!(store.held("/"), Ok(json!([])));
        assert_eq!(store.remove("/invoices/1"), Err(Refused::NoItem));
        store.add("/", fields(json!({}))).unwrap();
        assert_eq!(store.held("/2"), Ok(json!({"id": 2})));
        assert_eq!(store.held("/invoices"), Ok(json!([])));
    }

    #[test]
    fn it_keeps_no_more_than_its_limits_and_lets_the_oldest_go() {
        let mut store = Store::default();
        for number in 0..=ITEMS_MAX {
            store.add("/leads", fields(json!({ "n": number }))).unwrap();
        }
        let held = store.held("/leads").unwrap();
        assert_eq!(held.as_array().unwrap().len(), ITEMS_MAX);
        assert_eq!(held[0]["n"], 1);
        for number in 0..=RECEIVED_MAX {
            store.receive(Received {
                method: "GET".to_owned(),
                path: format!("/{number}"),
                body: Value::Null,
            });
        }
        let received = store.received();
        assert_eq!((received.len(), &*received[0].path), (RECEIVED_MAX, "/1"));
    }

    #[test]
    fn an_item_never_grows_over_its_limit() {
        let mut store = Store::default();
        let half = "x".repeat(ITEM_MAX_BYTES / 2);
        store.add("/leads", fields(json!({ "a": half }))).unwrap();
        let more = fields(json!({ "b": half }));
        assert_eq!(store.change("/leads/1", more), Err(Refused::TooLarge));
        assert_eq!(store.held("/leads/1").unwrap().get("b"), None);
    }
}
