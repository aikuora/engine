use super::items::{Item, items};
use super::{Source, is_module, judge, place, snake};

/// The breaches of a module `orders` with these files, each by its path in the module.
fn breaches(files: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<Source> = files
        .iter()
        .map(|(below, code)| Source::new(below, below, code))
        .collect();
    assert!(is_module(&sources), "not a module");
    judge(&sources)
        .into_iter()
        .map(|breach| format!("{}:{}: {}", breach.path, breach.line, breach.message))
        .collect()
}

const PORT: (&str, &str) = (
    "ports/order_store.rs",
    "pub trait OrderStore { fn keep(&self); }\n",
);

fn heads(code: &str) -> Vec<(usize, String)> {
    items(code)
        .iter()
        .map(|item: &Item| (item.line, item.summary()))
        .collect()
}

#[test]
fn a_file_is_placed_in_the_folder_directly_under_its_units_source() {
    assert_eq!(
        place("services/vault/src/keys/ports/cipher.rs"),
        Some(("vault", "keys", "ports/cipher.rs"))
    );
    assert_eq!(place("services/vault/src/main.rs"), None);
    assert_eq!(place("services/conductor/tests/e2e/x.rs"), None);
}

#[test]
fn a_folder_without_a_layer_or_an_index_is_no_module() {
    let source = |below: &str| Source::new(below, below, "");
    assert!(!is_module(&[source("requests.rs")]));
    assert!(is_module(&[source("mod.rs")]));
    assert!(is_module(&[source("domain/order.rs")]));
    assert!(is_module(&[source("domain.rs")]));
}

#[test]
fn a_name_is_split_where_its_words_begin() {
    for (name, words) in [
        ("Cipher", "cipher"),
        ("KeyStore", "key_store"),
        ("HTTPClient", "http_client"),
        ("OidcTokens", "oidc_tokens"),
        ("Sha256Hasher", "sha256_hasher"),
    ] {
        assert_eq!(snake(name), words);
    }
}

#[test]
fn an_index_holds_modules_and_what_it_re_exports() {
    let index = "//! Orders: `fn` and { in its documentation.\n\n#![rustfmt::skip]\nmod a;\npub mod b;\n\
                 #[cfg(test)]\npub(crate) mod c;\npub use a::{\n    A,\n    b::{B, C},\n};\n\
                 pub(super) use b::D;\n";
    assert_eq!(breaches(&[("mod.rs", index)]), Vec::<String>::new());
}

#[test]
fn an_index_holds_nothing_else() {
    for (code, held) in [
        ("pub fn a() {}", "fn a"),
        ("pub const fn a() {}", "fn a"),
        ("struct A;", "struct A"),
        ("impl A {}", "impl A"),
        ("const A: [u8; 2] = [1, 2];", "const A"),
        ("mod a { fn b() {} }", "mod a"),
        ("use a::B;", "use a"),
        ("macro_rules! a { () => {}; }", "macro_rules"),
    ] {
        let found = breaches(&[("domain/mod.rs", &format!("mod x;\n{code}\npub mod y;\n"))]);
        assert_eq!(found.len(), 1, "{code}: {found:?}");
        assert!(
            found[0].starts_with(&format!("domain/mod.rs:2: holds `{held}`")),
            "{found:?}"
        );
    }
}

#[test]
fn comments_and_literals_hold_no_item() {
    let code = "/* struct A { /* nested */ */\nconst A: &str = r#\"\nfn hidden() {}\"# ;\n\
                const B: char = '{';\nconst C: char = '\\'';\nfn d<'a>(x: &'a str) -> &'a str { \"}\" }\n\
                // struct E;\nstruct F;\n";
    assert_eq!(
        heads(code),
        [
            (2, "const A".to_owned()),
            (4, "const B".to_owned()),
            (5, "const C".to_owned()),
            (6, "fn d".to_owned()),
            (8, "struct F".to_owned()),
        ]
    );
}

#[test]
fn an_implementation_names_its_trait_and_its_type() {
    let implemented = |code: &str| {
        let found = items(code);
        let (of_trait, of_type) = found[0].implemented()?;
        Some(format!("{of_trait} for {of_type}"))
    };
    for (code, expected) in [
        ("impl Store for Pg {}", Some("Store for Pg")),
        (
            "impl<F: Fn(u8) -> u8> super::ports::Store<F> for a::Pg<F>\nwhere\n    F: Send,\n{}",
            Some("Store for Pg"),
        ),
        ("impl<'a> Store for &'a Pg {}", Some("Store for Pg")),
        ("impl Pg {}", None),
        ("fn a() {}", None),
    ] {
        assert_eq!(implemented(code).as_deref(), expected, "{code}");
    }
}

#[test]
fn each_file_of_ports_holds_the_trait_it_is_named_after() {
    assert_eq!(breaches(&[PORT]), Vec::<String>::new());
    let two = "pub trait OrderStore {}\npub trait Clock {}\n";
    let found = breaches(&[("ports/order_store.rs", two)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("ports/order_store.rs:2: the trait `Clock` goes in `clock.rs`"));
    let found = breaches(&[("ports/store.rs", "\npub(crate) trait OrderStore {}\n")]);
    assert_eq!(
        found,
        ["ports/store.rs:2: holds the trait `OrderStore`, so it is named `order_store.rs`"]
    );
    let found = breaches(&[("ports/errors.rs", "pub struct Failed;\n")]);
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn an_adapter_of_a_port_has_the_ports_name_after_its_own() {
    let adapter = |path: &str, of: &str| {
        let code = format!("pub struct {of};\nimpl OrderStore for {of} {{}}\n");
        breaches(&[PORT, (path, &code)])
    };
    for path in [
        "adapters/postgres_order_store.rs",
        "adapters/postgres_order_store/rows.rs",
    ] {
        assert_eq!(adapter(path, "PostgresOrderStore"), Vec::<String>::new());
    }
    for path in [
        "adapters/postgres.rs",
        "adapters/order_store.rs",
        "adapters/postgresorder_store.rs",
    ] {
        let found = adapter(path, "PostgresOrderStore");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("_order_store.rs"), "{found:?}");
    }
    let found = adapter("adapters/postgres_order_store.rs", "PgOrders");
    assert_eq!(
        found,
        [
            "adapters/postgres_order_store.rs:2: does `OrderStore` with the type `PgOrders`, \
             which has other words"
        ]
    );
}

#[test]
fn another_modules_type_keeps_its_name_when_it_does_a_port() {
    let code = "use crate::stock::Stock;\nimpl OrderStore for Stock {}\n";
    assert_eq!(
        breaches(&[PORT, ("adapters/stock_order_store.rs", code)]),
        Vec::<String>::new()
    );
}

#[test]
fn an_adapter_that_does_no_port_of_its_module_is_free_to_be_named() {
    let code = "pub struct Row;\nimpl From<Row> for u8 {}\nimpl Default for Row {}\n";
    assert_eq!(
        breaches(&[PORT, ("adapters/order_rows.rs", code)]),
        Vec::<String>::new()
    );
}

#[test]
fn an_adapter_that_serves_http_ends_in_routes() {
    for code in [
        "pub fn router() -> OpenApiRouter<App> { OpenApiRouter::new() }\n",
        "pub fn router() -> axum::Router { axum::Router::new() }\n",
        "#[utoipa::path(get, path = \"/v1/orders\")]\nasync fn list() {}\n",
    ] {
        assert_eq!(
            breaches(&[("adapters/order_routes.rs", code)]),
            Vec::<String>::new()
        );
        for path in ["adapters/http.rs", "adapters/routes.rs"] {
            let found = breaches(&[(path, code)]);
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(found[0].contains("_routes.rs"), "{found:?}");
        }
    }
    let mentioned =
        "// The Router is another file's.\npub fn status() -> &'static str { \"Router\" }\n";
    assert_eq!(
        breaches(&[("adapters/order_answers.rs", mentioned)]),
        Vec::<String>::new()
    );
}
