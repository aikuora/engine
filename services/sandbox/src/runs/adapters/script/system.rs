//! The system a script sees. `CPython` is compiled against WASI, the system interface of WebAssembly,
//! and imports all of it: this answers the few functions it calls on its own, with no argument,
//! variable or folder, a clock that stands at the script's saved moment and random numbers from its
//! saved seed. Every other function is refused, in its own words when its type has a way to say no,
//! and by ending the script otherwise, and is noted. No code that opens a file or a connection for a
//! script is here or in a library.

use sha2::{Digest as _, Sha256};
use wasmtime::component::types::{ComponentFunc, ComponentItem};
use wasmtime::component::{Component, Linker, LinkerInstance, Type, Val};
use wasmtime::{Engine, StoreContextMut};

use super::super::super::domain::Moment;

/// The most random bytes one call gives.
const RANDOM_MAX_BYTES: u64 = 64 * 1024;
/// The bytes one SHA-256 gives.
const BLOCK_BYTES: usize = 32;

/// A script's clock and random numbers: SHA-256 over its seed and a counter, so no library's update
/// changes the numbers of a script that waits.
pub struct System {
    moment: Moment,
    drawn: u64,
    block: Vec<u8>,
}

impl System {
    pub fn at(moment: Moment) -> Self {
        Self {
            moment,
            drawn: 0,
            block: Vec::new(),
        }
    }

    fn byte(&mut self) -> u8 {
        if let Some(byte) = self.block.pop() {
            return byte;
        }
        let digest = Sha256::new()
            .chain_update(self.moment.seed)
            .chain_update(self.drawn.to_be_bytes())
            .finalize();
        self.drawn += 1;
        self.block = digest[..BLOCK_BYTES].to_vec();
        self.block.pop().unwrap_or_default()
    }

    fn number(&mut self) -> u64 {
        (0..8).fold(0, |number, _| number << 8 | u64::from(self.byte()))
    }
}

/// What a store holds for the system of its script.
pub trait Systems {
    fn system(&mut self) -> &mut System;

    /// Notes that the script asked for `function` and did not get it.
    fn refuse(&mut self, function: &str);

    /// Ends the script for asking for what has no way to say no.
    fn end(&mut self) -> wasmtime::Error;
}

/// Defines in `linker` every function of WASI that `component` imports, then every other import it
/// has as one that traps.
pub fn link<T: Systems + 'static>(
    engine: &Engine,
    linker: &mut Linker<T>,
    component: &Component,
) -> wasmtime::Result<()> {
    for (name, item) in component.component_type().imports(engine) {
        let package = name.split('@').next().unwrap_or_default();
        let ComponentItem::ComponentInstance(instance) = item.ty else {
            continue;
        };
        if !package.starts_with("wasi:") {
            continue;
        }
        let mut functions = linker.instance(name)?;
        for (function, item) in instance.exports(engine) {
            if let ComponentItem::ComponentFunc(declared) = item.ty {
                define(&mut functions, (package, function), &declared)?;
            }
        }
    }
    linker.define_unknown_imports_as_traps(component)
}

/// Defines the `function` of `package`, declared as `declared`, in `functions`.
fn define<T: Systems + 'static>(
    functions: &mut LinkerInstance<'_, T>,
    (package, function): (&str, &str),
    declared: &ComponentFunc,
) -> wasmtime::Result<()> {
    let named = format!("{package}#{function}");
    let refusal = refusal(&named, declared);
    functions.func_new(function, move |store, _, given, results| {
        answer(store, (&named, refusal), given, results)
    })
}

/// The error `named` answers when it is refused, when its type has one.
fn refusal(named: &str, declared: &ComponentFunc) -> Option<&'static str> {
    let code = if named.starts_with("wasi:filesystem/") {
        "not-permitted"
    } else if named.starts_with("wasi:sockets/") {
        "access-denied"
    } else {
        return None;
    };
    let Some(Type::Result(result)) = declared.results().next() else {
        return None;
    };
    let Some(Type::Enum(codes)) = result.err() else {
        return None;
    };
    codes.names().any(|name| name == code).then_some(code)
}

/// Answers the function `named`, or refuses it with its `refusal`.
fn answer<T: Systems>(
    mut store: StoreContextMut<'_, T>,
    (named, refusal): (&str, Option<&'static str>),
    given: &[Val],
    results: &mut [Val],
) -> wasmtime::Result<()> {
    let host = store.data_mut();
    let answered = given_to_every_script(host.system(), named, given).or_else(|| {
        host.refuse(named);
        refusal.map(|code| Val::Result(Err(Some(Box::new(Val::Enum(code.to_owned()))))))
    });
    match (answered, results) {
        (Some(value), [result]) => {
            *result = value;
            Ok(())
        }
        _ => Err(host.end()),
    }
}

/// The answer of a function every script gets, by its name.
fn given_to_every_script(system: &mut System, named: &str, given: &[Val]) -> Option<Val> {
    Some(match named {
        "wasi:cli/environment#get-environment"
        | "wasi:cli/environment#get-arguments"
        | "wasi:filesystem/preopens#get-directories" => Val::List(Vec::new()),
        "wasi:cli/environment#initial-cwd" => Val::Option(None),
        "wasi:clocks/monotonic-clock#now" => Val::U64(0),
        "wasi:clocks/monotonic-clock#resolution" => Val::U64(1),
        "wasi:clocks/wall-clock#now" => time(system.moment.unix_seconds, 0),
        "wasi:clocks/wall-clock#resolution" => time(1, 0),
        _ => return random(system, named, given),
    })
}

/// The answer of a function that gives random numbers.
fn random(system: &mut System, named: &str, given: &[Val]) -> Option<Val> {
    match (named, given) {
        ("wasi:random/random#get-random-u64", []) => Some(Val::U64(system.number())),
        ("wasi:random/random#get-random-bytes", [Val::U64(count)])
            if *count <= RANDOM_MAX_BYTES =>
        {
            let bytes = (0..*count).map(|_| Val::U8(system.byte()));
            Some(Val::List(bytes.collect()))
        }
        ("wasi:random/insecure-seed#insecure-seed", []) => Some(Val::Tuple(vec![
            Val::U64(system.number()),
            Val::U64(system.number()),
        ])),
        _ => None,
    }
}

fn time(seconds: u64, nanoseconds: u32) -> Val {
    Val::Record(vec![
        ("seconds".to_owned(), Val::U64(seconds)),
        ("nanoseconds".to_owned(), Val::U32(nanoseconds)),
    ])
}
