//! The A2UI 1.0 message that shows a screen: one `createSurface`, whose components are its parts in
//! order, each named once and hung from its holder, the first of them `root`.

use serde_json::{Value, json};

use super::{Collection, MESSAGE_MAX_BYTES, Part, Refused, Screen, Titled};

/// The version of A2UI the message is written in.
const VERSION: &str = "1.0";
/// The component A2UI draws first.
const ROOT: &str = "root";

/// The message that shows `screen` as the surface `surface`, of the components `catalog` names;
/// refused when it is over its limit.
pub fn message(screen: &Screen, surface: &str, catalog: &str) -> Result<Value, Refused> {
    let mut writing = Writing::default();
    writing.holder("group", screen.title.as_deref(), &screen.parts);
    let message = json!({
        "version": VERSION,
        "createSurface": {
            "surfaceId": surface,
            "catalogId": catalog,
            "components": writing.components
        }
    });
    if message.to_string().len() > MESSAGE_MAX_BYTES {
        return Err(Refused::new(
            "",
            format!("drawn, it has over {MESSAGE_MAX_BYTES} bytes; show less"),
        ));
    }
    Ok(message)
}

#[derive(Default)]
struct Writing {
    components: Vec<Value>,
}

impl Writing {
    /// The id of the next component.
    fn next(&self) -> String {
        match self.components.len() {
            0 => ROOT.to_owned(),
            place => format!("n{place}"),
        }
    }

    /// Writes `component` under its own id: that id.
    fn put(&mut self, mut component: Value) -> String {
        let id = self.next();
        component["id"] = id.clone().into();
        self.components.push(component);
        id
    }

    /// Writes a component of `kind` and then what `held` writes, its children.
    fn holding(
        &mut self,
        (kind, title): (&str, Option<&str>),
        held: impl FnOnce(&mut Self) -> Vec<String>,
    ) -> String {
        let mut component = json!({"component": kind});
        if let Some(title) = title {
            component["title"] = title.into();
        }
        let place = self.components.len();
        let id = self.put(component);
        let children = held(self);
        self.components[place]["children"] = children.into();
        id
    }

    fn holder(&mut self, kind: &str, title: Option<&str>, parts: &[Part]) -> String {
        self.holding((kind, title), |writing| {
            parts.iter().map(|part| writing.part(part)).collect()
        })
    }

    fn value(&mut self, label: &str, value: &Value) -> String {
        self.put(json!({"component": "value", "label": label, "value": value}))
    }

    fn part(&mut self, part: &Part) -> String {
        match part {
            Part::Text(text) => self.put(json!({"component": "text", "text": text})),
            Part::Value(datum) => self.value(&datum.label, &datum.value),
            Part::Group(Titled { title, parts }) => self.holder("group", title.as_deref(), parts),
            Part::Record(Titled { title, parts }) => self.holder("record", title.as_deref(), parts),
            Part::Collection(collection) => self.collection(collection),
            Part::Component { name, data } => self.put(json!({"component": name, "data": data})),
        }
    }

    /// A row of a collection: a record with a value for each column.
    fn row(&mut self, columns: &[String], cells: &[Value]) -> String {
        self.holding(("record", None), |writing| {
            let cells = columns.iter().zip(cells);
            cells
                .map(|(label, value)| writing.value(label, value))
                .collect()
        })
    }

    /// A collection says its columns, so an empty one still has its header.
    fn collection(&mut self, collection: &Collection) -> String {
        let place = self.components.len();
        let id = self.holding(("collection", collection.title.as_deref()), |writing| {
            let rows = collection.rows.iter();
            rows.map(|cells| writing.row(&collection.columns, cells))
                .collect()
        });
        self.components[place]["columns"] = collection.columns.clone().into();
        id
    }
}
