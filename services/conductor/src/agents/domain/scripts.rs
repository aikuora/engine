//! `run_script`, what an agent with `scripts` offers its model beside its tools: how it is described,
//! with each of those tools as the function a script calls, and the script the model wrote with it.

use protocol::{SCRIPT_MAX_BYTES, ScriptTool, Tool};
use serde_json::{Value, json};

use crate::runs::RUN_SCRIPT;

/// The field of `run_script`'s input that holds the script.
const TEXT: &str = "script";

const ABOUT: &str = "\
Runs a Python script that calls your tools, and gives you only what it returns. Use it when an \
answer needs many rows or a calculation: read with the tools inside the script, add up there, and \
return only the result. For one simple call, call the tool itself.

- Each tool below is a function already defined. Call it with its input's fields by name; it gives \
back the tool's output as Python data. A tool that fails raises `ToolError`.
- The script's last expression is what it returns. What it prints reaches you too. Both together \
hold at most 32 KiB.
- `together(tool, inputs)` calls one tool with a list of inputs at once, as in \
`together(add_note, [{'text': 'a'}, {'text': 'b'}])`. Use it whenever you write more than one thing, so the \
person is asked once for all. It gives back, in order, an object for each input with `input`, `state`, \
`output` and `error`, and raises nothing for one that failed. `state` is `done`, `taken_out` (the person \
took it out), `refused` (the system did not allow a call of it; an earlier one may have happened), `failed`, `uncertain` (it was sent and may have happened, so do not repeat it) or \
`diverged`.
- It has Python's `json`, `csv`, `datetime`, `decimal`, `collections`, `itertools`, `re`, \
`statistics` and `math`, among others; import them as usual. It has no files, network, packages or \
waits.
- A tool that writes may wait for the person's approval; the script then goes on by itself. If they \
say no, it ends.

";

/// `run_script` as a model is offered it beside `tools`.
pub fn run_script(tools: &[Tool]) -> Tool {
    let functions: Vec<String> = script_tools(tools)
        .iter()
        .map(|tool| {
            format!(
                "{}({}): {}",
                tool.name,
                tool.fields.join(", "),
                tool.description
            )
        })
        .collect();
    Tool {
        name: RUN_SCRIPT.to_owned(),
        description: format!("{ABOUT}{}", functions.join("\n")),
        input_schema: json!({
            "type": "object",
            "properties": {TEXT: {"type": "string", "description": "The Python script."}},
            "required": [TEXT],
            "additionalProperties": false
        }),
    }
}

/// What a script may call of the tools a turn `offered`: each but `run_script` itself.
pub fn script_tools(offered: &[Tool]) -> Vec<ScriptTool> {
    offered
        .iter()
        .filter(|tool| tool.name != RUN_SCRIPT)
        .map(|tool| ScriptTool {
            name: tool.name.clone(),
            fields: fields(&tool.input_schema),
            description: tool.description.clone(),
        })
        .collect()
}

/// The fields of the input `schema` describes: those it requires, in its order, then the others.
fn fields(schema: &Value) -> Vec<String> {
    let required = schema["required"].as_array().into_iter().flatten();
    let mut fields: Vec<String> = required
        .filter_map(|field| field.as_str().map(str::to_owned))
        .collect();
    let declared = schema["properties"].as_object().into_iter().flatten();
    for (field, _) in declared {
        if !fields.contains(field) {
            fields.push(field.clone());
        }
    }
    fields
}

/// The script `input` holds, when it is one that can be kept and run.
pub fn script_of(input: &Value) -> Option<&str> {
    input[TEXT]
        .as_str()
        .filter(|text| text.len() <= SCRIPT_MAX_BYTES && !text.contains('\0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list_notes() -> Tool {
        Tool {
            name: "list_notes".to_owned(),
            description: "Lists the notes.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {"before": {"type": "string"}, "page": {"type": "integer"}},
                "required": ["page"]
            }),
        }
    }

    #[test]
    fn it_is_described_with_each_tool_its_input_and_its_description() {
        let offered = run_script(&[list_notes()]);
        assert!(
            offered
                .description
                .ends_with("list_notes(page, before): Lists the notes.")
        );
        assert_eq!(offered.input_schema["required"], json!([TEXT]));
    }

    #[test]
    fn a_script_may_call_each_tool_but_itself() {
        let offered = [list_notes(), run_script(&[list_notes()])];
        let names: Vec<_> = script_tools(&offered).into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["list_notes"]);
    }

    #[test]
    fn a_script_is_a_text_of_at_most_64_kib_without_nul() {
        assert_eq!(script_of(&json!({"script": "1 + 1"})), Some("1 + 1"));
        for input in [
            json!({}),
            json!({"script": 1}),
            json!("1 + 1"),
            json!({"script": "a\u{0}"}),
            json!({"script": "a".repeat(SCRIPT_MAX_BYTES + 1)}),
        ] {
            assert_eq!(script_of(&input), None);
        }
    }
}
