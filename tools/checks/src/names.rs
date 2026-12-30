//! Where the code of a module is and what its files are called, so a file's name says what it
//! holds: a layer is a folder; `mod.rs` is only an index; each file of `ports/` holds one trait and
//! takes its name; an adapter is named after the port it does, or ends in `_routes` when it serves
//! HTTP. A module is a folder directly under `services/<unit>/src/` with a `mod.rs` or a layer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::error::CheckError;
use crate::layers::LAYERS;
use crate::sources::{self, blank_tests};
use crate::violation::Violation;

use self::items::{Item, all_tokens, items};
use self::old::is_old;

mod items;
mod old;
#[cfg(test)]
mod tests;

pub const RULE: &str = "names";

const INDEX: &str = "mod.rs";
/// What an adapter that serves HTTP ends in.
const ROUTES: &str = "routes";
/// The types a file declares its routes with.
const ROUTERS: [&str; 3] = ["Router", "OpenApiRouter", "MethodRouter"];
/// The attribute that declares a route in the API's document.
const ROUTE_ATTRIBUTE: [&str; 4] = ["utoipa", ":", ":", "path"];

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let mut folders: BTreeMap<(String, String), Vec<Source>> = BTreeMap::new();
    for file in sources::rust_of_services(root)? {
        let Some((unit, module, below)) = place(&file.relative) else {
            continue;
        };
        if is_old(unit, module) {
            continue;
        }
        let source = Source::new(&file.relative, below, &blank_tests(&file.read()?));
        let folder = (unit.to_owned(), module.to_owned());
        folders.entry(folder).or_default().push(source);
    }
    Ok(folders
        .values()
        .filter(|files| is_module(files))
        .flat_map(|files| judge(files))
        .collect())
}

/// The unit, the folder directly under its `src/`, and the path below that folder.
fn place(relative: &str) -> Option<(&str, &str, &str)> {
    let (unit, inside) = relative.strip_prefix("services/")?.split_once('/')?;
    let (folder, below) = inside.strip_prefix("src/")?.split_once('/')?;
    Some((unit, folder, below))
}

/// A file of a module, its tests blanked.
struct Source {
    /// Relative to the repository's root.
    path: String,
    /// Relative to its module, such as `["ports", "key_store.rs"]`.
    below: Vec<String>,
    items: Vec<Item>,
    declares_routes: bool,
}

impl Source {
    fn new(path: &str, below: &str, code: &str) -> Self {
        let tokens = all_tokens(code);
        Self {
            path: path.to_owned(),
            below: below.split('/').map(str::to_owned).collect(),
            items: items(code),
            declares_routes: tokens.iter().any(|token| ROUTERS.contains(&&**token))
                || tokens
                    .windows(ROUTE_ATTRIBUTE.len())
                    .any(|window| window == ROUTE_ATTRIBUTE),
        }
    }

    fn is_index(&self) -> bool {
        self.below.last().is_some_and(|name| name == INDEX)
    }

    /// Whether the file is in the folder of `layer`.
    fn is_in(&self, layer: &str) -> bool {
        self.below.len() > 1 && self.below[0] == layer
    }

    /// The layer the file is, when it is one: a layer is a folder.
    fn as_layer(&self) -> Option<&'static str> {
        let [name] = self.below.as_slice() else {
            return None;
        };
        LAYERS
            .into_iter()
            .find(|layer| name.strip_suffix(".rs") == Some(layer))
    }

    /// The names the file goes by inside its layer: the folders that hold it, and its own.
    fn names(&self) -> impl Iterator<Item = &str> {
        self.below
            .iter()
            .skip(1)
            .map(|name| name.trim_end_matches(".rs"))
    }

    fn stem(&self) -> &str {
        self.names().last().unwrap_or_default()
    }

    /// The name that ends in `suffix` after some other words.
    fn named_after(&self, suffix: &str) -> Option<&str> {
        self.names().find(|name| {
            name.strip_suffix(suffix)
                .and_then(|rest| rest.strip_suffix('_'))
                .is_some_and(|rest| !rest.is_empty())
        })
    }

    fn traits(&self) -> impl Iterator<Item = (usize, &str)> {
        self.items
            .iter()
            .filter_map(|item| Some((item.line, item.named(&["trait"])?)))
    }

    fn breach(&self, line: usize, message: impl Into<String>) -> Violation {
        Violation::new(&self.path, line, RULE, message)
    }
}

fn is_module(files: &[Source]) -> bool {
    files.iter().any(|file| {
        file.below == [INDEX]
            || file.as_layer().is_some()
            || LAYERS.into_iter().any(|layer| file.is_in(layer))
    })
}

/// Every breach in the files of one module.
fn judge(files: &[Source]) -> Vec<Violation> {
    let in_layer = |layer| files.iter().filter(move |file| file.is_in(layer));
    let ports: BTreeSet<&str> = in_layer("ports")
        .flat_map(|file| file.traits().map(|(_, name)| name))
        .collect();
    let types: BTreeSet<&str> = in_layer("adapters")
        .flat_map(|file| &file.items)
        .filter_map(|item| item.named(&["struct", "enum", "type"]))
        .collect();
    let mut violations = Vec::new();
    for file in files {
        if let Some(layer) = file.as_layer() {
            let message = format!("`{layer}` is a file; a layer is always a folder");
            violations.push(file.breach(0, message));
        } else if file.is_index() {
            violations.extend(judge_index(file));
        } else if file.is_in("ports") {
            violations.extend(judge_port(file));
        } else if file.is_in("adapters") {
            violations.extend(judge_routes(file));
            violations.extend(judge_adapter(file, &ports, &types));
        }
    }
    violations
}

fn judge_index(file: &Source) -> Vec<Violation> {
    let logic = file.items.iter().filter(|item| !item.is_index());
    logic
        .map(|item| {
            let held = item.summary();
            let message = match item.named(&["trait"]) {
                Some(name) if file.is_in("ports") => {
                    format!("the trait `{name}` goes in `{}.rs`", snake(name))
                }
                _ => format!("holds `{held}`"),
            };
            let index = "`mod.rs` is only an index: its documentation, `mod` and `pub use`";
            file.breach(item.line, format!("{message}; {index}"))
        })
        .collect()
}

fn judge_port(file: &Source) -> Vec<Violation> {
    let traits: Vec<(usize, &str)> = file.traits().collect();
    match traits.as_slice() {
        [] => vec![file.breach(0, "holds no trait; each file of `ports/` holds one")],
        [(line, name)] if file.stem() != snake(name) => {
            let message = format!(
                "holds the trait `{name}`, so it is named `{}.rs`",
                snake(name)
            );
            vec![file.breach(*line, message)]
        }
        [_] => Vec::new(),
        [_, more @ ..] => more
            .iter()
            .map(|(line, name)| {
                let message = format!(
                    "the trait `{name}` goes in `{}.rs`; each file of `ports/` holds one trait",
                    snake(name)
                );
                file.breach(*line, message)
            })
            .collect(),
    }
}

fn judge_routes(file: &Source) -> Option<Violation> {
    (file.declares_routes && file.named_after(ROUTES).is_none()).then(|| {
        let message = "serves HTTP, so it is named `<what it serves>_routes.rs`";
        file.breach(0, message)
    })
}

/// An adapter does a port when it implements one of its module's `ports`. Its type is judged when
/// the module's adapters declare it, among `types`, and not when it is another module's.
fn judge_adapter(file: &Source, ports: &BTreeSet<&str>, types: &BTreeSet<&str>) -> Vec<Violation> {
    let mut violations = Vec::new();
    for item in &file.items {
        let Some((port, of)) = item.implemented() else {
            continue;
        };
        if !ports.contains(port) {
            continue;
        }
        let Some(name) = file.named_after(&snake(port)) else {
            let message = format!(
                "does the port `{port}`, so it is named `<technology or module>_{}.rs`",
                snake(port)
            );
            violations.push(file.breach(item.line, message));
            continue;
        };
        if types.contains(of) && of.to_lowercase() != name.replace('_', "") {
            let message = format!("does `{port}` with the type `{of}`, which has other words");
            violations.push(file.breach(item.line, message));
        }
    }
    violations
}

/// A type's name in the words of a file's: `KeyStore` as `key_store`.
fn snake(name: &str) -> String {
    let characters: Vec<char> = name.chars().collect();
    let mut words = String::new();
    for (at, character) in characters.iter().enumerate() {
        let after_word = at > 0 && !characters[at - 1].is_uppercase();
        let before_word = at > 0
            && characters
                .get(at + 1)
                .is_some_and(|next| next.is_lowercase());
        if character.is_uppercase() && (after_word || before_word) {
            words.push('_');
        }
        words.extend(character.to_lowercase());
    }
    words
}
