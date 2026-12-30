//! The names check: a file of a unit's module is where, and called what, the kind of thing it holds
//! says.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "names";

/// Fails on fixture `case` with a breach at `line` of `path`.
fn fails(case: &str, path: &'static str, line: u32, mentions: &'static str) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule: CHECK,
            path: Some(path),
            line: Some(line),
            mentions: Some(mentions),
        },
    )
}

#[test]
fn passes_when_each_file_says_what_it_holds() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn passes_on_a_listed_module_that_breaks_every_rule() -> Result<()> {
    assert_passes(CHECK, "pass-an-old-module")
}

#[test]
fn fails_on_a_module_not_in_the_list_of_old_ones() -> Result<()> {
    fails(
        "fail-a-module-not-listed",
        "services/conductor/src/orders/mod.rs",
        3,
        "only an index",
    )
}

#[test]
fn fails_on_a_trait_in_the_index_of_ports() -> Result<()> {
    fails(
        "fail-trait-in-ports-index",
        "services/sample/src/orders/ports/mod.rs",
        3,
        "goes in `order_store.rs`",
    )
}

#[test]
fn fails_on_two_traits_in_one_file_of_ports() -> Result<()> {
    fails(
        "fail-two-traits-in-one-port-file",
        "services/sample/src/orders/ports/order_store.rs",
        3,
        "holds one trait",
    )
}

#[test]
fn fails_on_a_ports_file_without_its_traits_name() -> Result<()> {
    fails(
        "fail-port-file-without-its-traits-name",
        "services/sample/src/orders/ports/store.rs",
        1,
        "named `order_store.rs`",
    )
}

#[test]
fn fails_on_an_adapter_without_its_ports_name() -> Result<()> {
    fails(
        "fail-adapter-without-its-ports-name",
        "services/sample/src/orders/adapters/postgres.rs",
        5,
        "_order_store.rs",
    )
}

#[test]
fn fails_on_an_adapter_that_serves_http_without_routes_in_its_name() -> Result<()> {
    fails(
        "fail-routes-without-their-name",
        "services/sample/src/orders/adapters/http.rs",
        0,
        "_routes.rs",
    )
}

#[test]
fn fails_on_a_function_in_an_index() -> Result<()> {
    fails(
        "fail-function-in-index",
        "services/sample/src/orders/mod.rs",
        3,
        "only an index",
    )
}

#[test]
fn fails_on_a_type_in_an_index() -> Result<()> {
    fails(
        "fail-type-in-index",
        "services/sample/src/orders/domain/mod.rs",
        2,
        "only an index",
    )
}

#[test]
fn fails_on_a_layer_that_is_a_file() -> Result<()> {
    fails(
        "fail-layer-that-is-a-file",
        "services/sample/src/orders/domain.rs",
        0,
        "always a folder",
    )
}
