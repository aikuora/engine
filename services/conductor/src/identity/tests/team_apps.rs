//! One issuer for a project's team and its apps: on an engine whose team issuer the project also
//! trusts for its end users, an admin governs through it, adds an app there, and is that app's end
//! user as the same person. Each kind of ID token still counts only where it was made for: the
//! engine's is no end user's, an app's signs no admin in, and a platform token governs nothing.

use serde_json::{Value, json};

use crate::platform::testing::{TEAM_CLIENT, TEAM_ISSUER};

use super::clients::CLI;
use super::exchange::{APP, basic, part, trading};
use super::team::{MEMBER, teamed};
use super::{Answer, Platformed};

/// A team project that trusts the team issuer for its end users too, with the engine's own client
/// id as the platform's there.
async fn sharing() -> Platformed {
    let (teamed, _) = teamed().await;
    let shared = json!({"name": "acme-shared", "team": true, "oidc": [
        {"issuer": TEAM_ISSUER, "client_id": TEAM_CLIENT}
    ]});
    let made = teamed.make(&shared).await;
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    Platformed {
        project: made.json()["id"].as_str().unwrap().to_owned(),
        ..teamed
    }
}

impl Platformed {
    /// Adds `client_id` at the team issuer with the governance token `token`, `MEMBER` signing in
    /// again there for it: what performing the act answers.
    async fn add_team_app(&self, token: &str, client_id: &str) -> Answer {
        let app = json!({"issuer": TEAM_ISSUER, "client_id": client_id});
        let asked = self
            .ask(token, &json!({"kind": "add_app", "app": app}))
            .await;
        assert_eq!(
            asked.status,
            201,
            "{}",
            String::from_utf8_lossy(&asked.body)
        );
        let act = asked.json()["id"].as_str().unwrap().to_owned();
        let extra = [("issuer", TEAM_ISSUER), ("act", act.as_str())];
        let started = self.client_start(CLI, &extra).await;
        let back = self
            .team_returned(started, MEMBER, |claims| self.key.sign(&claims))
            .await;
        let code = back.back("code").unwrap();
        self.act_codes.lock().unwrap().insert(act.clone(), code);
        self.perform(token, &act, &json!({})).await
    }

    /// The claims of an ID token the team issuer made for `audience` about `MEMBER`.
    async fn team_id_claims(&self, audience: &str) -> Value {
        let mut claims = self.id_claims(MEMBER).await;
        claims["iss"] = json!(TEAM_ISSUER);
        claims["aud"] = json!(audience);
        claims
    }
}

#[tokio::test]
async fn one_issuer_signs_in_a_projects_admin_and_the_end_user_of_its_app_as_one_person_in_postgres()
 {
    let platform = sharing().await;
    let governing = platform.team_token(MEMBER).await;
    assert_eq!(platform.governs(&governing).await, 200);
    let added = platform.add_team_app(&governing, APP).await;
    assert_eq!(
        added.status,
        200,
        "{}",
        String::from_utf8_lossy(&added.body)
    );
    let secret = added.json()["secret"].as_str().unwrap().to_owned();
    let id_token = platform.key.sign(&platform.team_id_claims(APP).await);
    let app = Some(basic(APP, &secret));
    let traded = platform
        .exchange_in(&platform.project, app, trading(&id_token))
        .await;
    assert_eq!(
        traded.status,
        200,
        "{}",
        String::from_utf8_lossy(&traded.body)
    );
    let token = traded.json()["access_token"].as_str().unwrap().to_owned();
    let person = platform.person_of(TEAM_ISSUER, MEMBER).await.unwrap();
    assert_eq!(part(&token, 1)["sub"], json!(person));
    assert_eq!(platform.count("person").await, 1, "the admin and end user");
    assert_eq!(platform.governs(&token).await, 401, "it governs nothing");
    assert_eq!(platform.governs(&governing).await, 200, "nor stops it");
}

#[tokio::test]
async fn an_id_token_of_the_shared_issuer_counts_only_for_the_client_it_was_made_for_in_postgres() {
    let platform = sharing().await;
    let governing = platform.team_token(MEMBER).await;
    // The engine's own client is the platform's there, so no app can be it.
    let engines = platform.add_team_app(&governing, TEAM_CLIENT).await;
    assert_eq!(engines.status, 409);
    let added = platform.add_team_app(&governing, APP).await;
    let secret = added.json()["secret"].as_str().unwrap().to_owned();
    // An admin's ID token, made for the engine, is no end user's.
    let mut claims = platform.team_id_claims(TEAM_CLIENT).await;
    claims["aikuora_project_admin"] = json!([platform.project]);
    let refused = platform
        .exchange_in(
            &platform.project,
            Some(basic(APP, &secret)),
            trading(&platform.key.sign(&claims)),
        )
        .await;
    assert_eq!(
        (refused.status, refused.json()),
        (400, json!({"error": "invalid_grant"}))
    );
    // An app's signs no admin in, whatever its role claim says.
    let answer = platform
        .team_sign_in(MEMBER, |mut claims| {
            claims["aud"] = json!(APP);
            platform.key.sign(&claims)
        })
        .await;
    assert_eq!(answer.back("reason").as_deref(), Some("provider"));
    assert_eq!(answer.back("code"), None);
}
