//! Scripts run on the component the image carries, built by `repo:build-script`, with a shop made up
//! for them in place of `conductor`: what they give, what stops them, and what they cannot reach.

mod limits;
mod notices;
mod repeats;
mod shop;
mod system;

use std::fs::File;
use std::path::PathBuf;

use super::super::super::domain::{Moment, SCRIPT_LIMITS};
use super::*;
use crate::keys::{KEY_BYTES, Key};
use shop::Shop;

const QUESTIONS: &str = include_str!("../../../../script/tests/questions.py");
const PIECES: &str = include_str!("../../../../script/tests/pieces.py");
/// The moment every script here reads, 2026-12-29T12:00:00Z.
const NOON: u64 = 1_798_545_600;

/// A script of a file of them: its name, its text, and what it is to give, if the file says.
struct Written {
    name: &'static str,
    text: &'static str,
    gives: Option<&'static str>,
}

/// The scripts of `file`, each from `# == <name>` to `# => <what it gives>` or the next one.
fn written(file: &'static str) -> Vec<Written> {
    let scripts = file.split("# == ").skip(1);
    scripts
        .map(|script| {
            let (name, rest) = script.split_once('\n').unwrap();
            let (text, gives) = match rest.split_once("# => ") {
                Some((text, gives)) => (text, Some(gives.trim_end())),
                None => (rest, None),
            };
            Written { name, text, gives }
        })
        .collect()
}

/// The folder `repo:build-script` leaves the component in.
fn built() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/script")
}

/// A runtime within `limits`. The compiled component is kept beside the built one, since each test
/// is a process of its own and compiling it takes seconds; the first holds the others meanwhile.
async fn runtime(limits: ScriptLimits) -> PythonRuntime {
    let component = ScriptComponent::at(&built().join("script.wasm"))
        .expect("`moon run repo:build-script` builds the component of the tests");
    let key = Key::read(&[7; KEY_BYTES][..]).unwrap();
    let kept = Kept::new(built().join("compiled"), key);
    let runtime = PythonRuntime::new(component, kept, limits).unwrap();
    let lock = File::create(built().join("compiling")).unwrap();
    lock.lock().unwrap();
    runtime.loaded().await.unwrap();
    runtime
}

fn script(runtime: &PythonRuntime, text: &str) -> Work {
    Work {
        run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
        text: text.to_owned(),
        tools: shop::tools(),
        moment: Moment {
            unix_seconds: NOON,
            seed: [42; 32],
        },
        component_sha256: runtime.component_sha256().to_owned(),
    }
}

/// How `text` ends in `runtime`, calling the tools of a new shop.
async fn ran(runtime: &PythonRuntime, text: &str) -> ScriptRun {
    let script = script(runtime, text);
    runtime
        .run(&script, Shop::new(), Signals::default())
        .await
        .unwrap()
}

fn returned(value: &str) -> ScriptEnded {
    ScriptEnded::Returned(value.to_owned())
}

#[tokio::test]
async fn it_answers_twenty_questions_about_a_shop_exactly() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let mut questions = written(QUESTIONS);
    let every = questions.remove(0);
    assert_eq!(questions.len(), 20);
    for question in questions {
        let run = ran(&runtime, &format!("{}\n{}", every.text, question.text)).await;
        assert_eq!(
            run.ended,
            returned(question.gives.unwrap()),
            "{}",
            question.name
        );
        assert_eq!(run.refused, [""; 0], "{}", question.name);
    }
}

#[tokio::test]
async fn it_runs_the_python_a_model_writes() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let pieces = written(PIECES);
    assert_eq!(pieces.len(), 86);
    for piece in pieces {
        let run = ran(&runtime, piece.text).await;
        assert_eq!(run.ended, returned(piece.gives.unwrap()), "{}", piece.name);
        assert_eq!(run.refused, [""; 0], "{}", piece.name);
    }
}

#[tokio::test]
async fn a_tool_takes_its_input_by_name_or_in_order_and_its_failure_can_be_caught() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let run = ran(
        &runtime,
        "try:\n    get_order('nope')\nexcept ToolError as error:\n    print(error)\n\
         [get_order('O0001')['id'], get_order(id='O0002')['id']]",
    )
    .await;
    assert_eq!(run.ended, returned(r#"["O0001", "O0002"]"#));
    assert_eq!(run.printed, "get_order: there is no `nope`\n");
}

#[tokio::test]
async fn an_input_over_its_limit_fails_its_tool_and_is_not_asked_for() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let text = "try:\n    get_order('x' * 70000)\nexcept ToolError as error:\n    print(error)";
    let (script, shop) = (script(&runtime, text), Shop::new());
    let run = runtime.run(&script, shop.clone(), Signals::default());
    assert_eq!(
        run.await.unwrap().printed,
        "get_order: its input is over 64 KiB\n"
    );
    assert_eq!(shop.asked(), []);
}

#[tokio::test]
async fn an_error_says_its_line() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    for (text, message, line) in [
        (
            "a = 1\nb = a['x']",
            "TypeError: 'int' object is not subscriptable",
            2,
        ),
        (
            "def f():\n    return missing\n\nf()",
            "NameError: name 'missing' is not defined",
            2,
        ),
        ("a = 1\nif a\n    pass", "SyntaxError: expected ':'", 2),
        (
            "get_order('O1', 2)",
            "TypeError: get_order() takes 1 arguments but 2 were given",
            1,
        ),
        (
            "x = 1\nfloat('nan')",
            "ValueError: Out of range float values are not JSON compliant: nan",
            0,
        ),
    ] {
        let line = (line > 0).then_some(line);
        let message = message.to_owned();
        assert_eq!(
            ran(&runtime, text).await.ended,
            ScriptEnded::Failed { message, line }
        );
    }
}

#[tokio::test]
async fn a_script_that_began_on_another_component_does_not_go_on() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let mut script = script(&runtime, "1");
    script.component_sha256 = "0".repeat(64);
    let run = runtime.run(&script, Shop::new(), Signals::default()).await;
    assert_eq!(run.unwrap_err().0, ENGINE_CHANGED);
}

#[test]
fn a_component_with_no_sha256_beside_it_is_refused() {
    assert!(ScriptComponent::at(&built().join("other.wasm")).is_err());
}
