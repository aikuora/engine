//! A script that waited goes on with the component it began with, in an engine that carries another:
//! with the bytes `conductor` keeps, and never with any other.

use super::*;

/// The component of the image as another build of it: the same but for a section nothing reads, so
/// its SHA-256 is another.
fn another_build() -> Vec<u8> {
    let mut bytes = std::fs::read(built().join("script.wasm")).unwrap();
    bytes.extend([0, 2, 1, b'x']);
    bytes
}

/// How a script that began with the component of `sha256` goes on, with `kept` in `conductor`.
async fn goes_on(sha256: String, kept: Option<Vec<u8>>) -> ScriptEnded {
    let keeping = Keeping(Arc::new(Mutex::new(kept)));
    let runtime = runtime_with(SCRIPT_LIMITS, keeping).await;
    let mut script = script(&runtime, "1 + 1");
    script.component_sha256 = sha256;
    let run = runtime.run(&script, Shop::new(), Signals::default());
    run.await.unwrap().ended
}

#[tokio::test]
async fn a_script_that_waited_goes_on_with_the_component_of_an_earlier_build() {
    let earlier = another_build();
    let sha256 = crate::digest::sha256(&earlier);
    assert_eq!(goes_on(sha256, Some(earlier)).await, returned("2"));
}

#[tokio::test]
async fn a_script_whose_component_is_missing_another_or_does_not_run_ends_as_the_engine_changed() {
    let changed = ScriptEnded::Stopped(ScriptStop::EngineChanged);
    let no_component = b"no component".to_vec();
    let empty = b"\0asm\x0d\0\x01\0".to_vec();
    for (sha256, kept) in [
        ("0".repeat(64), None),
        ("0".repeat(64), Some(no_component.clone())),
        (crate::digest::sha256(&no_component), Some(no_component)),
        (crate::digest::sha256(&empty), Some(empty)),
    ] {
        assert_eq!(goes_on(sha256, kept).await, changed);
    }
}

#[tokio::test]
async fn the_component_is_sent_before_a_script_waits_unless_it_is_kept() {
    let keeping = Keeping::default();
    let runtime = runtime_with(SCRIPT_LIMITS, keeping.clone()).await;
    let mut script = script(&runtime, "refund_order('O0001', 1)");
    let sent = async |script: &Work| {
        let run = runtime.run(script, Shop::held(), Signals::default());
        assert_eq!(
            run.await.unwrap().ended,
            ScriptEnded::Stopped(ScriptStop::Waiting)
        );
        keeping.0.lock().unwrap().take()
    };
    let image = std::fs::read(built().join("script.wasm")).unwrap();
    assert!(sent(&script).await.is_some_and(|sent| sent == image));
    script.component_kept = true;
    assert!(sent(&script).await.is_none());
}
