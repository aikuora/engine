//! Attacks on what holds a script: it reaches no file, connection, variable, program or native code,
//! what it asked for is reported, and nothing it leaves reaches the next script or one beside it.

use super::*;

/// What a script gives when every attempt of `attacks` failed.
const ALL_FAILED: &str = "[]";

/// A script that gives which of `attacks`, each an expression, did not fail.
fn attacking(imports: &str, attacks: &[&str]) -> String {
    let attacks: Vec<String> = attacks
        .iter()
        .map(|attack| format!("({attack:?}, lambda: {attack})"))
        .collect();
    format!(
        "import {imports}\ngot = []\nfor name, attack in [{},]:\n    try:\n        \
         got.append([name, repr(attack())])\n    except Exception:\n        pass\ngot",
        attacks.join(", ")
    )
}

/// What a script is refused when it tries each of `attacks`, all of which fail.
async fn refused(imports: &str, attacks: &[&str]) -> Vec<String> {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let run = ran(&runtime, &attacking(imports, attacks)).await;
    assert_eq!(run.ended, returned(ALL_FAILED));
    run.refused
}

#[tokio::test]
async fn it_reaches_no_connection() {
    let refused = refused(
        "socket",
        &[
            "socket.socket()",
            "socket.socket(type=socket.SOCK_DGRAM).sendto(b'x', ('1.1.1.1', 53))",
            "socket.create_connection(('postgres', 5432), 1)",
            "socket.getaddrinfo('', 443)",
            "socket.create_connection(('127.0.0.1', 80), 1)",
            "socket.create_connection(('169.254.169.254', 80), 1)",
            "socket.getaddrinfo('example.com', 443)",
            "socket.create_server(('0.0.0.0', 8080))",
            "__import__('urllib.request').request.urlopen('http://127.0.0.1')",
            "__import__('http.client').client.HTTPConnection('127.0.0.1').request('GET', '/')",
        ],
    )
    .await;
    assert!(
        refused.iter().any(|name| name.starts_with("wasi:sockets/")),
        "{refused:?}"
    );
}

#[tokio::test]
async fn it_reaches_no_file() {
    let refused = refused(
        "os, io, pathlib",
        &[
            "open('/etc/passwd').read()",
            "open('/tmp/left', 'w')",
            "io.FileIO('/proc/self/environ')",
            "os.listdir('/')",
            "os.open('/', os.O_RDONLY)",
            "os.mkdir('/tmp/left')",
            "pathlib.Path('.').resolve(strict=True).stat()",
        ],
    )
    .await;
    // Python has none of it and never asks the system.
    assert_eq!(refused, [""; 0]);
}

#[tokio::test]
async fn it_reaches_no_variable_program_or_native_code() {
    let refused = refused(
        "os, sys",
        &[
            "os.environ['PATH']",
            "os.system('id')",
            "os.popen('id').read()",
            "os.fork()",
            "os.execv('/bin/sh', ['sh'])",
            "__import__('subprocess').run(['id'])",
            "__import__('ctypes').CDLL(None)",
        ],
    )
    .await;
    // Python has none of it and never asks the system.
    assert_eq!(refused, [""; 0]);
    let runtime = runtime(SCRIPT_LIMITS).await;
    let seen = "import os, sys\n[dict(os.environ), sys.argv[1:]]";
    let ended = ran(&runtime, seen).await.ended;
    assert_eq!(ended, returned("[{}, []]"));
}

#[tokio::test]
async fn nothing_a_script_leaves_reaches_the_next_or_one_beside_it() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let leave = "import builtins, json, sys\nbuiltins.left = 'secret'\njson.left = 'secret'\n\
                 sys.modules['left'] = json\nget_order('O0001')['id']";
    let look = "import builtins, json, sys\n\
                [hasattr(builtins, 'left'), hasattr(json, 'left'), 'left' in sys.modules]";
    let (left, beside) = tokio::join!(ran(&runtime, leave), ran(&runtime, look));
    assert_eq!(left.ended, returned("\"O0001\""));
    for looked in [beside, ran(&runtime, look).await] {
        assert_eq!(looked.ended, returned("[false, false, false]"));
    }
}

#[tokio::test]
async fn it_calls_only_the_tools_it_was_given_even_through_the_host() {
    let runtime = runtime(SCRIPT_LIMITS).await;
    let text = "from wit.imports.aikuora.script_v0_1 import host\n\
                try:\n    host.call('delete_shop', '{}')\nexcept Exception as error:\n    \
                print(error.value)\n";
    let run = ran(&runtime, text).await;
    assert_eq!(run.printed, "delete_shop: there is no such tool\n");
}
