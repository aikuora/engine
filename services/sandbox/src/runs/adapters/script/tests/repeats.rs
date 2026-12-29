//! A script that waited runs again from its first line, and is to ask for the same tools and give
//! the same result, whatever it reads that changes between two runs.

use super::*;

const REPEATS: &str = include_str!("../../../../../script/tests/repeats.py");

#[tokio::test]
async fn it_repeats_itself_when_it_runs_again() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    for repeat in written(REPEATS) {
        let script = script(&runtime, repeat.text);
        let (first, held, again) = (Shop::new(), Shop::held(), Shop::new());
        let run = |shop: &Shop| runtime.run(&script, shop.clone(), Signals::default());
        let ended = run(&first).await.unwrap().ended;
        // Stopped at its first change, as when that waits for an approval.
        let _waited = run(&held).await.unwrap();
        assert_eq!(run(&again).await.unwrap().ended, ended, "{}", repeat.name);
        assert_eq!(again.asked(), first.asked(), "{}", repeat.name);
        assert!(first.asked().starts_with(&held.asked()), "{}", repeat.name);
    }
}

#[tokio::test]
async fn a_change_that_waits_ends_the_attempt_even_when_the_script_catches_it() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let text = "try:\n    refund_order('O0001', 1)\nexcept BaseException:\n    pass\n\
                get_order('O0002')";
    let (script, shop) = (script(&runtime, text), Shop::held());
    let run = runtime.run(&script, shop.clone(), Signals::default());
    assert_eq!(
        run.await.unwrap().ended,
        ScriptEnded::Stopped(ScriptStop::Waiting)
    );
    assert_eq!(shop.asked().len(), 1);
}

#[tokio::test]
async fn its_numbers_come_from_its_seed() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let mut script = script(
        &runtime,
        "import random, uuid\n[random.random(), str(uuid.uuid4())]",
    );
    let run = |script: &Work| {
        let script = script.clone();
        let runtime = &runtime;
        async move {
            let run = runtime.run(&script, Shop::new(), Signals::default());
            run.await.unwrap().ended
        }
    };
    let first = run(&script).await;
    assert_eq!(run(&script).await, first);
    script.moment.seed = [43; 32];
    assert_ne!(run(&script).await, first);
}
