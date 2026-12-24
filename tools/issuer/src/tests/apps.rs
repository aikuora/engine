//! An app's sign-in: a client the control port adds, with a code for a registered address, its
//! secret at the token endpoint, the person's email and a refresh token when it asks for them, and
//! never the engine's role claim.

use axum::http::StatusCode;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::{
    Answer, CHALLENGE, CLIENT, MEMBER, PROJECT, REDIRECT, Started, VERIFIER, form, send, started,
    started_with,
};
use crate::{Issuer, Settings, StartError, control};

const APP: &str = "notes-app";
/// A secret that form-encoding changes.
const SECRET: &str = "a secret+with:every&part=1";
const CALLBACK: &str = "http://localhost:5173/callback";
const EMAIL: &str = "ada@example.com";
const SCOPES: &str = "openid email offline_access";

/// HTTP Basic of `client_id` and `secret`, each form-encoded first.
fn basic(client_id: &str, secret: &str) -> String {
    let [client_id, secret] = [client_id, secret].map(crate::provider::encoded);
    format!("Basic {}", STANDARD.encode(format!("{client_id}:{secret}")))
}

fn client() -> Value {
    json!({"secret": SECRET, "redirect_uris": ["http://localhost:5173/other", CALLBACK]})
}

/// The issuer with `APP`, and `MEMBER` with a project and an email.
async fn with_app() -> Started {
    let issuer = started();
    let person = json!({"projects": [PROJECT], "email": EMAIL});
    assert_eq!(issuer.set(MEMBER, &person).await, StatusCode::NO_CONTENT);
    assert_eq!(issuer.add(APP, &client()).await, StatusCode::NO_CONTENT);
    issuer
}

/// That `answer` is `status` with the OAuth error `error`.
fn refused(answer: &Answer, status: StatusCode, error: &str) {
    assert_eq!(
        (answer.status, answer.json()),
        (status, json!({"error": error}))
    );
}

impl Started {
    /// Adds the client `id` on the control port with `body`.
    async fn add(&self, id: &str, body: &Value) -> StatusCode {
        let request = axum::http::Request::put(format!("/clients/{id}"))
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        send(control::router(self.issuer.clone()), request)
            .await
            .status
    }

    /// A code of `client_id`'s sign-in of `MEMBER`, asking for `scope`.
    async fn app_code(&self, client_id: &str, scope: &str) -> String {
        let asked = [
            ("client_id", client_id),
            ("redirect_uri", CALLBACK),
            ("scope", scope),
        ];
        self.code(MEMBER, &asked).await
    }

    /// The trade of `code` for `CALLBACK`, authenticated by `authorization`.
    async fn app_trade(&self, code: &str, authorization: &str) -> Answer {
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", CALLBACK),
            ("code_verifier", VERIFIER),
        ];
        self.token(&fields, Some(authorization)).await
    }

    /// `APP`'s answer once it signed `MEMBER` in asking for `scope`.
    async fn app_signed_in(&self, scope: &str) -> Value {
        let code = self.app_code(APP, scope).await;
        let traded = self.app_trade(&code, &basic(APP, SECRET)).await;
        assert_eq!(traded.status, StatusCode::OK);
        traded.json()
    }

    /// The refresh with `refresh_token`, authenticated by `authorization`.
    async fn refresh(&self, refresh_token: &str, authorization: &str) -> Answer {
        let fields = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ];
        self.token(&fields, Some(authorization)).await
    }

    /// The claims of the ID token `answer` gave `APP`.
    async fn app_claims(&self, answer: &Value) -> Value {
        let id_token = answer["id_token"].as_str().unwrap();
        self.verified_for(APP, id_token).await
    }
}

#[tokio::test]
async fn an_app_signs_a_person_in_with_their_email_and_never_the_engines_role_claim() {
    let issuer = with_app().await;
    let claims = issuer.app_claims(&issuer.app_signed_in(SCOPES).await).await;
    assert_eq!(
        (&claims["sub"], &claims["azp"], &claims["nonce"]),
        (&json!(MEMBER), &json!(APP), &json!("n-1"))
    );
    assert_eq!(
        (&claims["email"], &claims["email_verified"]),
        (&json!(EMAIL), &json!(true))
    );
    assert!(claims.get("aikuora_project_admin").is_none(), "{claims}");
}

#[tokio::test]
async fn an_app_gets_only_what_its_scopes_ask_for() {
    let issuer = with_app().await;
    let answer = issuer.app_signed_in("openid").await;
    assert!(answer.get("refresh_token").is_none());
    let claims = issuer.app_claims(&answer).await;
    assert!(claims.get("email").is_none() && claims.get("email_verified").is_none());
    // Someone with no email has none to give.
    issuer.set(MEMBER, &json!({"projects": []})).await;
    let claims = issuer.app_claims(&issuer.app_signed_in(SCOPES).await).await;
    assert!(claims.get("email").is_none() && claims.get("email_verified").is_none());
    // The engine gets neither, whatever it asks for.
    issuer
        .set(MEMBER, &json!({"projects": [PROJECT], "email": EMAIL}))
        .await;
    let code = issuer.code(MEMBER, &[("scope", SCOPES)]).await;
    let engines = issuer.trade(&code, VERIFIER).await.json();
    assert!(engines.get("refresh_token").is_none());
    let claims = issuer.verified(engines["id_token"].as_str().unwrap()).await;
    assert!(claims.get("email").is_none());
    assert_eq!(claims["aikuora_project_admin"], json!([PROJECT]));
}

#[tokio::test]
async fn an_app_authenticates_with_its_secret_in_basic_or_in_the_form_and_by_nothing_else() {
    let issuer = with_app().await;
    let code = issuer.app_code(APP, SCOPES).await;
    let fields = |client_id, secret| {
        [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", CALLBACK),
            ("code_verifier", VERIFIER),
            ("client_id", client_id),
            ("client_secret", secret),
        ]
    };
    let right = basic(APP, SECRET);
    let assertion = issuer.assertion();
    let jwt_bearer = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
    let mut asserting = fields(APP, SECRET).to_vec();
    asserting.push(("client_assertion_type", jwt_bearer));
    asserting.push(("client_assertion", assertion.as_str()));
    let public = fields(APP, "")[..5].to_vec();
    let refusals = [
        (fields(APP, "wrong").to_vec(), None),
        (fields("unknown", SECRET).to_vec(), None),
        (fields(CLIENT, SECRET).to_vec(), None),
        (public.clone(), None),
        (public.clone(), Some(basic(APP, "wrong"))),
        (public, Some("Bearer token".to_owned())),
        // Two methods at once, or two clients.
        (fields(APP, SECRET).to_vec(), Some(right.clone())),
        (asserting, None),
        (fields("unknown", "")[..5].to_vec(), Some(right)),
    ];
    for (asked, authorization) in refusals {
        let answer = issuer.token(&asked, authorization.as_deref()).await;
        refused(&answer, StatusCode::UNAUTHORIZED, "invalid_client");
    }
    // None of them spent the code.
    let posted = issuer.token(&fields(APP, SECRET), None).await;
    assert_eq!(posted.status, StatusCode::OK);
}

#[tokio::test]
async fn an_app_is_sent_back_only_to_an_address_it_registered_and_with_s256() {
    let issuer = with_app().await;
    let longer = format!("{CALLBACK}/more");
    for address in [REDIRECT, longer.as_str()] {
        let asked = [("client_id", APP), ("redirect_uri", address)];
        let answer = issuer.authorize(MEMBER, &asked).await;
        assert_eq!(
            (answer.status, answer.location),
            (StatusCode::BAD_REQUEST, None)
        );
    }
    let plain = [
        ("client_id", APP),
        ("redirect_uri", CALLBACK),
        ("code_challenge_method", "plain"),
    ];
    let answer = issuer.authorize(MEMBER, &plain).await;
    assert_eq!(answer.back("error").as_deref(), Some("invalid_request"));
}

#[tokio::test]
async fn a_code_trades_only_for_the_client_it_was_given_to() {
    let issuer = with_app().await;
    issuer.add("other-app", &client()).await;
    let code = issuer.app_code(APP, SCOPES).await;
    let other = issuer.app_trade(&code, &basic("other-app", SECRET)).await;
    refused(&other, StatusCode::BAD_REQUEST, "invalid_grant");
    // Nor does an app trade the engine's, or the engine an app's.
    let asked = [("redirect_uri", CALLBACK)];
    let engines = issuer.code(MEMBER, &asked).await;
    let taken = issuer.app_trade(&engines, &basic(APP, SECRET)).await;
    refused(&taken, StatusCode::BAD_REQUEST, "invalid_grant");
    let asked = [("client_id", APP), ("redirect_uri", REDIRECT)];
    issuer
        .add(APP, &json!({"secret": SECRET, "redirect_uris": [REDIRECT]}))
        .await;
    let apps = issuer.code(MEMBER, &asked).await;
    let taken = issuer.trade(&apps, VERIFIER).await;
    refused(&taken, StatusCode::BAD_REQUEST, "invalid_grant");
}

#[tokio::test]
async fn a_refresh_token_renews_the_id_token_for_its_client_alone() {
    let issuer = with_app().await;
    issuer.add("other-app", &client()).await;
    let first = issuer.app_signed_in(SCOPES).await;
    let refresh = first["refresh_token"].as_str().unwrap();
    let other = issuer.refresh(refresh, &basic("other-app", SECRET)).await;
    refused(&other, StatusCode::BAD_REQUEST, "invalid_grant");
    let wrong = issuer.refresh(refresh, &basic(APP, "wrong")).await;
    refused(&wrong, StatusCode::UNAUTHORIZED, "invalid_client");
    let unknown = issuer.refresh("unknown", &basic(APP, SECRET)).await;
    refused(&unknown, StatusCode::BAD_REQUEST, "invalid_grant");
    // It renews as often as asked, with the person as they are then.
    let moved = json!({"projects": [PROJECT], "email": "ada@new.example"});
    issuer.set(MEMBER, &moved).await;
    let signed_in = issuer.app_claims(&first).await;
    for _ in 0..2 {
        let renewed = issuer.refresh(refresh, &basic(APP, SECRET)).await;
        assert_eq!(renewed.status, StatusCode::OK);
        let claims = issuer.app_claims(&renewed.json()).await;
        assert_eq!(
            (&claims["sub"], &claims["auth_time"], &claims["email"]),
            (
                &json!(MEMBER),
                &signed_in["auth_time"],
                &json!("ada@new.example")
            )
        );
        assert!(claims.get("nonce").is_none());
        assert!(claims.get("aikuora_project_admin").is_none());
    }
}

#[tokio::test]
async fn disabling_a_person_ends_their_refresh_tokens_for_good() {
    let issuer = with_app().await;
    let answer = issuer.app_signed_in(SCOPES).await;
    let refresh = answer["refresh_token"].as_str().unwrap();
    for disabled in [true, false] {
        let person = json!({"projects": [], "email": EMAIL, "disabled": disabled});
        issuer.set(MEMBER, &person).await;
        let ended = issuer.refresh(refresh, &basic(APP, SECRET)).await;
        refused(&ended, StatusCode::BAD_REQUEST, "invalid_grant");
    }
}

#[tokio::test]
async fn adding_a_client_again_replaces_its_secret_and_addresses() {
    let issuer = with_app().await;
    let moved = "http://localhost:6000/callback";
    let replaced = json!({"secret": "another", "redirect_uris": [moved]});
    assert_eq!(issuer.add(APP, &replaced).await, StatusCode::NO_CONTENT);
    let old = [("client_id", APP), ("redirect_uri", CALLBACK)];
    let answer = issuer.authorize(MEMBER, &old).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    let stale = issuer.refresh("any", &basic(APP, SECRET)).await;
    refused(&stale, StatusCode::UNAUTHORIZED, "invalid_client");
    let current = issuer.refresh("any", &basic(APP, "another")).await;
    refused(&current, StatusCode::BAD_REQUEST, "invalid_grant");
}

#[tokio::test]
async fn the_control_port_takes_only_a_client_that_is_not_the_engines() {
    let issuer = started();
    assert_eq!(issuer.add(CLIENT, &client()).await, StatusCode::CONFLICT);
    for id in ["with%20space", &"c".repeat(256)] {
        assert_eq!(issuer.add(id, &client()).await, StatusCode::BAD_REQUEST);
    }
    for body in [
        json!({"secret": "", "redirect_uris": [CALLBACK]}),
        json!({"secret": SECRET, "redirect_uris": []}),
        json!({"secret": SECRET, "redirect_uris": ["app://callback"]}),
        json!({"secret": SECRET, "redirect_uris": [format!("{CALLBACK}#part")]}),
        json!({"secret": SECRET, "redirect_uris": vec![CALLBACK; 33]}),
        json!({"secret": SECRET}),
        json!({"secret": SECRET, "redirect_uris": [CALLBACK], "admin": true}),
    ] {
        let status = issuer.add(APP, &body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    for email in [String::new(), "e".repeat(321)] {
        let body = json!({"projects": [], "email": email});
        let status = issuer.set(MEMBER, &body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn a_request_that_names_no_one_signs_in_the_default_person_when_there_is_one() {
    let unnamed = form(&[
        ("client_id", CLIENT),
        ("redirect_uri", REDIRECT),
        ("response_type", "code"),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
    ]);
    let path = format!("/authorize?{unnamed}");
    let answer = started().get(&path).await;
    assert_eq!(answer.back("error").as_deref(), Some("access_denied"));

    let issuer = started_with(Some("dev"));
    let subject = |answer: Answer| {
        let (issuer, code) = (&issuer, answer.back("code").unwrap());
        async move {
            let traded = issuer.trade(&code, VERIFIER).await.json();
            issuer.verified(traded["id_token"].as_str().unwrap()).await["sub"].clone()
        }
    };
    assert_eq!(subject(issuer.get(&path).await).await, json!("dev"));
    // Whom a request names comes first, known or not.
    issuer.set(MEMBER, &json!({"projects": []})).await;
    let named = issuer.authorize(MEMBER, &[]).await;
    assert_eq!(subject(named).await, json!(MEMBER));
    let stranger = issuer.authorize("stranger", &[]).await;
    assert_eq!(stranger.back("error").as_deref(), Some("access_denied"));
    issuer
        .set("dev", &json!({"projects": [], "disabled": true}))
        .await;
    let disabled = issuer.get(&path).await;
    assert_eq!(disabled.back("error").as_deref(), Some("access_denied"));
}

#[test]
fn a_default_person_must_be_a_subject() {
    let settings = Settings {
        issuer: super::ISSUER.to_owned(),
        client_id: CLIENT.to_owned(),
        engine_key: crate::assertion::testing::EngineKey::new().public,
        default_person: Some("s".repeat(256)),
    };
    assert!(matches!(
        Issuer::new(&settings),
        Err(StartError::DefaultPerson)
    ));
}
