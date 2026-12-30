//! What the provider answers when nothing is scripted: fixed rules, over the tools the request
//! lists, that anyone can predict. It never reasons, so the same request always gets the same
//! answer.

use std::cmp::Reverse;
use std::ops::Range;

use serde_json::{Value, json};

use crate::example;
use crate::script::{Answer, Choice};

/// What a request with nothing scripted is answered from.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    /// What it last says; `None` when it says nothing.
    pub said: Option<Said>,
    /// The tools it lists, in its order.
    pub tools: Vec<Tool>,
    /// The provider kind of its dialect, whose key replaces the test model with a real one.
    pub kind: &'static str,
}

/// What a request last says: the person's text, or a tool's result as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Asked(String),
    Result(String),
}

/// A tool a request lists, by its name and the JSON Schema of its input.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: String,
    pub schema: Value,
}

/// The phrases it knows by heart: `add a note <text>` and `list my notes`.
const ADD_PHRASE: &str = "add a note ";
const LIST_PHRASE: &str = "list my notes";
/// The tool an agent shows a screen with: a word of too many messages, so only `/show` calls it.
const SHOW: &str = "show";

/// The answer to `asked`: a tool's result is answered with that result, and a person's text with
/// the first of these that applies: a phrase it knows, a tool called with `/`, a tool it names, or
/// what this model is and how to use it.
pub fn answer(asked: &Asked) -> Answer {
    let message = match &asked.said {
        Some(Said::Result(result)) => return say(result.clone()),
        Some(Said::Asked(message)) => message.trim(),
        None => "",
    };
    if let Some(choice) = phrase(message, &asked.tools) {
        return choice;
    }
    if let Some(command) = message.strip_prefix('/') {
        return called(command, asked);
    }
    match named(message, &asked.tools) {
        Some((tool, rest)) => with_rest(tool, rest),
        None => say(help(asked)),
    }
}

fn say(text: String) -> Answer {
    Answer {
        text: vec![text],
        ..Answer::default()
    }
}

fn choose(tool: &str, input: Value) -> Answer {
    Answer {
        choices: vec![Choice {
            tool: tool.to_owned(),
            input,
        }],
        ..Answer::default()
    }
}

/// The choice of a phrase it knows, unless the request lists tools and the phrase's is not one.
fn phrase(message: &str, tools: &[Tool]) -> Option<Answer> {
    let (tool, input) = if let Some(note) = message.strip_prefix(ADD_PHRASE) {
        ("add_note", json!({ "text": note }))
    } else if message == LIST_PHRASE {
        ("list_notes", json!({}))
    } else {
        return None;
    };
    let offered = tools.is_empty() || tools.iter().any(|listed| listed.name == tool);
    offered.then(|| choose(tool, input))
}

/// The answer to `/<tool> {json}`, `command` being what follows the `/`. The input is chosen as
/// given, even one the tool's schema refuses, so the platform's own refusal can be seen; with no
/// input, a tool that requires none is called with `{}`.
fn called(command: &str, asked: &Asked) -> Answer {
    let end = command
        .find(|character: char| character.is_whitespace() || character == '{')
        .unwrap_or(command.len());
    let (name, input) = (&command[..end], command[end..].trim());
    let Some(tool) = asked.tools.iter().find(|tool| tool.name == name) else {
        return say(format!("This agent has no tool `{name}`.\n{}", help(asked)));
    };
    if input.is_empty() {
        return with_nothing(tool);
    }
    match serde_json::from_str(input) {
        Ok(input @ Value::Object(_)) => choose(name, input),
        Ok(_) => not_called(tool, "its input is not a JSON object"),
        Err(error) => not_called(tool, &format!("its input is not valid JSON: {error}")),
    }
}

/// The answer to a message that names `tool`, `rest` being the rest of it: the tool's text, when
/// it takes a single one.
fn with_rest(tool: &Tool, rest: String) -> Answer {
    match text_field(&tool.schema) {
        Some(field) if !rest.is_empty() => {
            let mut input = json!({});
            input[field] = Value::String(rest);
            choose(&tool.name, input)
        }
        _ => with_nothing(tool),
    }
}

/// Calls `tool` with `{}`, or, when it requires more, answers with its example.
fn with_nothing(tool: &Tool) -> Answer {
    if example::required(&tool.schema).is_empty() {
        choose(&tool.name, json!({}))
    } else {
        not_called(tool, "it needs more input than the message gives")
    }
}

fn not_called(tool: &Tool, why: &str) -> Answer {
    say(format!(
        "I did not call `{}`: {why}. This works:\n{}",
        tool.name,
        typed(tool)
    ))
}

/// A message that calls `tool` when typed.
fn typed(tool: &Tool) -> String {
    format!("/{} {}", tool.name, example::input(&tool.schema))
}

fn help(asked: &Asked) -> String {
    let tools = if asked.tools.is_empty() {
        "This agent has no tools.".to_owned()
    } else {
        let examples: Vec<String> = asked.tools.iter().map(typed).collect();
        format!(
            "To call one of this agent's tools, type its line:\n{}",
            examples.join("\n")
        )
    };
    format!(
        "I am a test model: I follow fixed rules and do not reason.\n{tools}\n\
For a real model, set its provider's key: aikuora keys set {}",
        asked.kind
    )
}

/// The field a tool's single text goes in: its only field, or else the only one it requires, when
/// that field takes any text.
fn text_field(schema: &Value) -> Option<&str> {
    let field = example::only_field(schema).or_else(|| match example::required(schema)[..] {
        [field] => Some(field),
        _ => None,
    })?;
    let taken = &schema["properties"][field];
    let is_text = match &taken["type"] {
        Value::Array(kinds) => kinds.iter().any(|kind| kind == "string"),
        kind => kind == "string",
    };
    let any = ["enum", "const", "format", "pattern"]
        .iter()
        .all(|limit| taken.get(limit).is_none());
    (is_text && any).then_some(field)
}

/// The tool `message` names, by its name or by its name's words in a row, in any case, and the
/// rest of the message. Of several, the one named first; of those named at the same place, the one
/// whose name has more words; and then the one the request lists first. Never `show`.
fn named<'a>(message: &str, tools: &'a [Tool]) -> Option<(&'a Tool, String)> {
    let said = words(message);
    let (at, Reverse(count), tool) = tools
        .iter()
        .filter(|tool| tool.name != SHOW)
        .filter_map(|tool| {
            let name = words(&tool.name);
            // A name with no words is named by nothing, and no window is empty.
            let count = Some(name.len()).filter(|count| *count > 0)?;
            let same = |window: &[Word]| window.iter().zip(&name).all(|(a, b)| a.text == b.text);
            let at = said.windows(count).position(same)?;
            Some((at, Reverse(count), tool))
        })
        .min_by_key(|(at, count, _)| (*at, *count))?;
    let (first, last) = (&said[at].place, &said[at + count - 1].place);
    let before = message[..first.start].trim();
    let after = message[last.end..]
        .trim_start_matches(|character: char| character.is_whitespace() || character == ':')
        .trim_end();
    let rest = [before, after].map(str::to_owned);
    Some((tool, rest.join(" ").trim().to_owned()))
}

/// A word of a text, in lowercase, and where it is.
struct Word {
    text: String,
    place: Range<usize>,
}

/// The words of `text`: its runs of letters and digits, so `_` parts a tool's name into its words.
fn words(text: &str) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    for (at, character) in text.char_indices() {
        if !character.is_alphanumeric() {
            continue;
        }
        let end = at + character.len_utf8();
        match words.last_mut() {
            Some(word) if word.place.end == at => {
                word.place.end = end;
                word.text.extend(character.to_lowercase());
            }
            _ => words.push(Word {
                text: character.to_lowercase().collect(),
                place: at..end,
            }),
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Asked, Said, Tool, answer};
    use crate::script::Answer;

    fn tool(name: &str, schema: Value) -> Tool {
        Tool {
            name: name.to_owned(),
            schema,
        }
    }

    /// Tools no other source file names: one that takes a text, one that takes more, and one that
    /// takes nothing.
    fn tools() -> Vec<Tool> {
        vec![
            tool(
                "water_fern",
                json!({
                    "type": "object", "properties": {"place": {"type": "string"}},
                    "required": ["place"],
                }),
            ),
            tool(
                "repot",
                json!({
                    "type": "object",
                    "properties": {"plant": {"type": "string"}, "litres": {"type": "integer"}},
                    "required": ["plant", "litres"],
                }),
            ),
            tool("count_ferns", json!({"type": "object"})),
        ]
    }

    fn asked(message: &str, tools: Vec<Tool>) -> Answer {
        answer(&Asked {
            said: Some(Said::Asked(message.to_owned())),
            tools,
            kind: "anthropic",
        })
    }

    /// The tool and the input `message` chooses among `tools`.
    fn chosen(message: &str, tools: Vec<Tool>) -> (String, Value) {
        let answer = asked(message, tools);
        assert_eq!(answer.text, [""; 0], "{message}");
        let [choice] = &answer.choices[..] else {
            panic!("{message}: {answer:?}");
        };
        (choice.tool.clone(), choice.input.clone())
    }

    /// What `message` is answered with when it calls nothing.
    fn told(message: &str, tools: Vec<Tool>) -> String {
        let answer = asked(message, tools);
        assert_eq!(answer.choices, [], "{message}");
        answer.text.concat()
    }

    #[test]
    fn a_slash_calls_the_tool_with_the_input_as_given() {
        for (message, name, input) in [
            (
                r#"/water_fern {"place": "hall"}"#,
                "water_fern",
                json!({"place": "hall"}),
            ),
            (
                r#"/water_fern{"other": 1}"#,
                "water_fern",
                json!({"other": 1}),
            ),
            ("/count_ferns", "count_ferns", json!({})),
        ] {
            assert_eq!(chosen(message, tools()), (name.to_owned(), input));
        }
    }

    #[test]
    fn a_named_tool_that_takes_a_single_text_gets_the_rest_of_the_message() {
        for (message, place) in [
            ("water_fern in the hall", "in the hall"),
            ("Water fern: in the hall", "in the hall"),
            ("please water fern by the door", "please by the door"),
            ("the Ñandú's room, WATER FERN", "the Ñandú's room,"),
        ] {
            assert_eq!(
                chosen(message, tools()),
                ("water_fern".to_owned(), json!({ "place": place }))
            );
        }
        let one_required = json!({
            "properties": {"place": {"type": "string"}, "litres": {"type": "integer"}},
            "required": ["place"],
        });
        assert_eq!(
            chosen("mist hall", vec![tool("mist", one_required)]).1,
            json!({"place": "hall"})
        );
        assert_eq!(
            chosen("now count ferns please", tools()),
            ("count_ferns".to_owned(), json!({}))
        );
    }

    #[test]
    fn only_whole_words_in_a_row_name_a_tool() {
        for message in ["water the fern", "waterfern hall", "water ferns", "ok"] {
            assert!(told(message, tools()).contains("test model"), "{message}");
        }
    }

    #[test]
    fn a_screen_is_shown_only_when_asked_with_its_slash() {
        let listed = || vec![tool("show", json!({})), tool("fern", json!({}))];
        assert_eq!(chosen("show the fern", listed()).0, "fern");
        assert!(told("show it", listed()).contains("test model"));
        assert_eq!(
            chosen(r#"/show {"content": []}"#, listed()),
            ("show".to_owned(), json!({"content": []}))
        );
    }

    #[test]
    fn of_two_tools_named_the_first_wins_then_the_longer_name() {
        let listed = || {
            ["fern", "water", "water_fern"]
                .map(|name| tool(name, json!({})))
                .to_vec()
        };
        assert_eq!(chosen("water fern", listed()).0, "water_fern");
        assert_eq!(chosen("water a fern", listed()).0, "water");
        assert_eq!(chosen("fern: water fern", listed()).0, "fern");
    }

    #[test]
    fn a_tool_that_needs_more_or_whose_json_is_broken_is_answered_with_an_example_that_works() {
        for (message, why) in [
            ("repot the fern", "it needs more input"),
            ("/repot", "it needs more input"),
            ("water fern", "it needs more input"),
            (r#"/repot {"plant": "fern""#, "not valid JSON"),
            ("/repot [1]", "not a JSON object"),
        ] {
            let text = told(message, tools());
            assert!(text.contains(why), "{text}");
            let example = text.lines().last().unwrap();
            let name = message.trim_start_matches('/').split(' ').next().unwrap();
            assert!(chosen(example, tools()).0.starts_with(name), "{example}");
        }
        assert!(told("/repot", tools()).ends_with(r#"/repot {"litres":1,"plant":"text"}"#));
    }

    #[test]
    fn a_text_that_must_be_one_of_some_is_never_taken_from_the_message() {
        let schema = json!({
            "properties": {"size": {"type": "string", "enum": ["low", "high"]}},
            "required": ["size"],
        });
        let text = told("prune tall", vec![tool("prune", schema)]);
        assert!(text.ends_with(r#"/prune {"size":"low"}"#), "{text}");
    }

    #[test]
    fn anything_else_says_it_is_a_test_model_and_how_to_use_it() {
        let text = told("hello", tools());
        assert!(text.contains("I am a test model"));
        assert!(text.ends_with("aikuora keys set anthropic"));
        let examples: Vec<&str> = text.lines().filter(|line| line.starts_with('/')).collect();
        assert_eq!(examples.len(), 3);
        for (example, tool) in examples.iter().zip(tools()) {
            assert_eq!(chosen(example, tools()).0, tool.name);
        }
        assert!(told("/prune {}", tools()).starts_with("This agent has no tool `prune`."));
        assert!(told("hello", Vec::new()).contains("This agent has no tools."));
    }

    #[test]
    fn a_phrase_it_knows_works_only_where_its_tool_may_be_called() {
        let notes = vec![tool("add_note", json!({})), tool("list_notes", json!({}))];
        for listed in [Vec::new(), notes] {
            assert_eq!(
                chosen("add a note water fern", listed.clone()),
                ("add_note".to_owned(), json!({"text": "water fern"}))
            );
            assert_eq!(
                chosen("list my notes", listed),
                ("list_notes".to_owned(), json!({}))
            );
        }
        assert!(told("list my notes", tools()).contains("test model"));
    }
}
