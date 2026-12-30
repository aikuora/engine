//! The tree of a list: several writes one person approves with one answer, each shown whole. What no longer
//! fits in a list goes in the next one, so nothing is ever cut or left out.

use super::{Node, Shown, answers, described, facts};

/// The most writes of a list, and the most bytes of its tree as JSON. A tree of that size still fits in a
/// message of 1 MiB that holds each call as text inside JSON, which writes each quote and backslash twice.
pub const LIST_WRITES_MAX: usize = 50;
pub const LIST_MAX_BYTES: usize = 384 * 1024;
/// The id of the root of a list's tree.
const LIST: &str = "list";

/// Which list of how many a list is, how many writes it holds, and how many they all hold.
#[derive(Clone, Copy)]
struct Numbers {
    number: u32,
    of: u32,
    count: u32,
    total: u32,
}

/// The longest numbers there are, with which a list is measured before its own are known.
const LONGEST: Numbers = Numbers {
    number: u32::MAX,
    of: u32::MAX,
    count: u32::MAX,
    total: u32::MAX,
};

/// The root of each list of the writes `kinds`, which hold in each item those shown together, in order.
/// The lists hold the writes in that same order, each as many as fit.
pub fn list_trees(kinds: Vec<Vec<Shown>>) -> Vec<Node> {
    let lists: Vec<(String, Vec<Node>)> = kinds.into_iter().flat_map(split).collect();
    let total = lists.iter().map(|(_, writes)| writes.len()).sum();
    let of = count(lists.len());
    (1..)
        .zip(lists)
        .map(|(number, (description, writes))| {
            let numbers = Numbers {
                number,
                of,
                count: count(writes.len()),
                total: count(total),
            };
            root(numbers, &description, writes)
        })
        .collect()
}

/// The writes `shown`, all of one endpoint, as the lists that hold them, each with the tool's description.
fn split(shown: Vec<Shown>) -> Vec<(String, Vec<Node>)> {
    let description = shown
        .first()
        .map_or_default(|first| first.description.clone());
    let empty = bytes(&root(LONGEST, &description, Vec::new()));
    let mut lists: Vec<Vec<Node>> = Vec::new();
    let mut held = usize::MAX;
    for each in shown {
        // Measured at the last place, whose id is the longest, and with the comma before it.
        let more = bytes(&write(LIST_WRITES_MAX, each.clone())) + 1;
        match lists.last_mut() {
            Some(list)
                if list.len() < LIST_WRITES_MAX && held.saturating_add(more) <= LIST_MAX_BYTES =>
            {
                held += more;
                list.push(write(list.len() + 1, each));
            }
            _ => {
                held = empty + more;
                lists.push(vec![write(1, each)]);
            }
        }
    }
    lists
        .into_iter()
        .map(|writes| (description.clone(), writes))
        .collect()
}

/// The write `shown` at `place` of its list: its call with every fact, its ids naming the place.
fn write(place: usize, shown: Shown) -> Node {
    let id = format!("write-{place}");
    Node::Effect {
        children: facts(&format!("{id}-"), shown.facts).collect(),
        id,
        tool: shown.tool,
        connector: shown.connector,
        host: shown.host,
        method: shown.method,
        path: shown.path,
        write: shown.write,
    }
}

fn root(numbers: Numbers, description: &str, writes: Vec<Node>) -> Node {
    let mut children: Vec<Node> = described(description.to_owned()).into_iter().collect();
    children.extend(writes);
    children.extend(answers());
    Node::List {
        id: LIST.to_owned(),
        number: numbers.number,
        of: numbers.of,
        count: numbers.count,
        total_count: numbers.total,
        children,
    }
}

/// The bytes of `node` as JSON; one that could not be written fills a list by itself.
fn bytes(node: &Node) -> usize {
    serde_json::to_string(node).map_or(LIST_MAX_BYTES, |text| text.len())
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::{Value, json};

    use super::super::Travel;
    use super::*;

    fn shown(text: &str) -> Shown {
        Shown {
            tool: "add_note".to_owned(),
            connector: "notes".to_owned(),
            host: "api.notes.example".to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
            write: true,
            facts: vec![
                ("text".to_owned(), Travel::Body, json!(text)),
                ("n".to_owned(), Travel::Body, json!(7)),
            ],
            description: "Adds a note.".to_owned(),
        }
    }

    fn numbers(root: &Node) -> [u32; 4] {
        match root {
            Node::List {
                number,
                of,
                count,
                total_count,
                ..
            } => [*number, *of, *count, *total_count],
            _ => panic!("no list"),
        }
    }

    /// Every id under `node`.
    fn ids(node: &Value) -> Vec<String> {
        let mut found = vec![node["id"].as_str().unwrap().to_owned()];
        for child in node["children"].as_array().into_iter().flatten() {
            found.extend(ids(child));
        }
        found
    }

    #[test]
    fn a_list_shows_the_description_once_and_every_fact_of_every_write_under_its_own_id() {
        let roots = list_trees(vec![vec![shown("one"), shown("two")]]);
        assert_eq!(roots.len(), 1);
        assert_eq!(numbers(&roots[0]), [1, 1, 2, 2]);
        assert_eq!(roots[0].writes(), ["write-1", "write-2"]);
        let written = serde_json::to_value(&roots[0]).unwrap();
        let fact = |write: u32, name: &str, value: Value| {
            json!({"kind": "fact", "id": format!("write-{write}-fact-{name}"), "name": name,
                   "in": "body", "value": value})
        };
        let write = |place: u32, text: &str| {
            json!({"kind": "effect", "id": format!("write-{place}"), "tool": "add_note",
                   "connector": "notes", "host": "api.notes.example", "method": "POST",
                   "path": "/notes", "write": true,
                   "children": [fact(place, "text", json!(text)), fact(place, "n", json!(7))]})
        };
        assert_eq!(
            written["children"],
            json!([
                {"kind": "text", "id": "description", "text": "Adds a note."},
                write(1, "one"),
                write(2, "two"),
                {"kind": "action", "id": "approve", "action": "approve"},
                {"kind": "action", "id": "reject", "action": "reject"},
            ])
        );
        let ids = ids(&written);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    }

    #[test]
    fn a_list_closes_at_its_most_writes_and_says_which_of_how_many_it_is() {
        let many = |count: usize| (0..count).map(|_| shown("hello")).collect::<Vec<_>>();
        let made: Vec<_> = list_trees(vec![many(120), many(1)])
            .iter()
            .map(numbers)
            .collect();
        assert_eq!(
            made,
            [
                [1, 4, 50, 121],
                [2, 4, 50, 121],
                [3, 4, 20, 121],
                [4, 4, 1, 121],
            ]
        );
        assert_eq!(list_trees(Vec::new()), []);
    }

    /// Approvals attack 29: what no longer fits is in another list, whole, and none passes its limit.
    #[test]
    fn a_list_of_long_writes_closes_before_its_limit_and_loses_none() {
        let texts: Vec<String> = (0..50)
            .map(|n| format!("{n}{}", "\"\\".repeat(15_000)))
            .collect();
        let roots = list_trees(vec![texts.iter().map(|text| shown(text)).collect()]);
        assert!(roots.len() > 1);
        let mut found = Vec::new();
        for root in &roots {
            let written = serde_json::to_string(root).unwrap();
            assert!(written.len() <= LIST_MAX_BYTES);
            // Each call as text inside JSON, as a message of `aikuora dev --stdio` holds it.
            assert!(serde_json::to_string(&written).unwrap().len() < 1024 * 1024);
            let read: Value = serde_json::from_str(&written).unwrap();
            let children = read["children"].as_array().unwrap();
            let writes = children.iter().filter(|node| node["kind"] == "effect");
            found.extend(
                writes.map(|node| node["children"][0]["value"].as_str().unwrap().to_owned()),
            );
        }
        assert_eq!(found, texts);
    }
}
