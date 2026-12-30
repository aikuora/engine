//! `together`, with which a script calls one tool with many inputs at once.

use super::*;

const TOGETHER: &str = include_str!("../../../../../script/tests/together.py");

#[tokio::test]
async fn it_calls_a_tool_with_many_inputs_and_tells_each_apart() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    for piece in written(TOGETHER) {
        let run = ran(&runtime, piece.text).await;
        assert_eq!(run.ended, returned(piece.gives.unwrap()), "{}", piece.name);
    }
}

#[tokio::test]
async fn each_input_takes_a_place_of_its_own_among_the_calls() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let text = "get_order('O0001')\n\
                together(tag_customer, [{'id': 'a', 'tag': 'b'}, {'id': 'c', 'tag': 'd'}])\n\
                get_order('O0002')\n1";
    let (script, shop) = (script(&runtime, text), Shop::new());
    let run = runtime.run(&script, shop.clone(), Signals::default());
    assert_eq!(run.await.unwrap().ended, returned("1"));
    let places: Vec<u32> = shop.asked().iter().map(|asked| asked.sequence).collect();
    assert_eq!(places, [1, 2, 3, 4]);
}

/// What waits ends the attempt, even when the script catches it; run again, it asks for the same.
#[tokio::test]
async fn changes_that_wait_together_end_the_attempt_and_are_asked_for_again() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let text = "try:\n    done = together(refund_order, [{'id': n, 'amount': 1} for n in 'abc'])\n\
                except BaseException:\n    done = []\n\
                [o.state for o in done]";
    let (script, held, again) = (script(&runtime, text), Shop::held(), Shop::new());
    let run = |shop: &Shop| runtime.run(&script, shop.clone(), Signals::default());
    let stopped = run(&held).await.unwrap().ended;
    assert_eq!(stopped, ScriptEnded::Stopped(ScriptStop::Waiting));
    let ended = run(&again).await.unwrap().ended;
    assert_eq!(ended, returned(r#"["done", "done", "done"]"#));
    assert_eq!(again.asked(), held.asked());
}
