use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use clients::clients_file::ClientsFile;
use http_body_util::BodyExt;
use maintenance::maintenance::Maintenance;
use maintenance_actions::chat::Heard;
use maintenance_actions::testing::FakeChat;
use maintenance_api::identity::Clients;
use maintenance_domain::conversation::Wrote;
use maintenance_domain::ids::{ChatMessage, ClientId, PressToken, QuestionId, QuestionKey};
use maintenance_domain::question::Choice;
use maintenance_store::Database;
use serde_json::{Value, json};
use tower::ServiceExt;

#[cfg(test)]
async fn call(
    router: &Router,
    method: Method,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));

    let response = router.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

    (status, body)
}

#[tokio::test]
async fn a_service_asks_the_operator_answers_and_the_answer_waits_for_the_service_until_it_is_read()
{
    let folder = tempfile::tempdir().unwrap();
    let clients_path = folder.path().join("clients.toml");
    std::fs::write(
        &clients_path,
        "[[client]]\nid = \"shopper\"\ntoken = \"shopper-token\"\n\n\
         [[client]]\nid = \"telegram\"\ntoken = \"telegram-token\"\n",
    )
    .unwrap();
    let clients = ClientsFile::read(&clients_path).unwrap();
    let database = Database::open(&folder.path().join("maintenance.db")).await.unwrap();
    let chat = Arc::new(FakeChat::default());
    let maintenance = Maintenance::new(&database, chat.clone(), Clients::new(&clients));
    let router = maintenance.router();
    let listen = maintenance.listen();

    let note = json!({"text": "Dubizzle answers again"});
    let told = call(&router, Method::POST, "/notes", "shopper-token", Some(note)).await;
    let question =
        json!({"text": "John Doe asks to use the shopper", "choices": ["Let in", "Turn away"]});
    let asked = call(
        &router,
        Method::PUT,
        "/questions/access-100",
        "shopper-token",
        Some(question.clone()),
    )
    .await;
    let asked_again = call(
        &router,
        Method::PUT,
        "/questions/access-100",
        "shopper-token",
        Some(question),
    )
    .await;
    let commands = json!({"commands": [{"name": "status", "about": "how the mirror is"}]});
    let registered = call(
        &router,
        Method::PUT,
        "/commands",
        "telegram-token",
        Some(commands),
    )
    .await;

    let key = QuestionKey::new("access-100").unwrap();
    let choice = Choice::new(QuestionId::new(&ClientId::new("shopper"), &key), 0);
    listen
        .take(Heard::Pressed {
            press: PressToken::new("press-1"),
            choice: Some(choice),
        })
        .await;
    listen
        .take(Heard::Wrote(Wrote::new(
            ChatMessage::new(70),
            "/status now",
            None,
        )))
        .await;

    let (status, said) = call(&router, Method::GET, "/said?wait=1", "shopper-token", None).await;
    let answer_id = said["said"][0]["id"].as_str().unwrap().to_owned();
    let forgotten = call(
        &router,
        Method::DELETE,
        &format!("/said/{answer_id}"),
        "shopper-token",
        None,
    )
    .await;
    let forgotten_again = call(
        &router,
        Method::DELETE,
        &format!("/said/{answer_id}"),
        "shopper-token",
        None,
    )
    .await;
    let left = call(&router, Method::GET, "/said", "shopper-token", None).await;
    let (_, commanded) = call(&router, Method::GET, "/said", "telegram-token", None).await;
    let stranger = call(&router, Method::GET, "/said", "no-token", None).await;

    assert_eq!(told, (StatusCode::NO_CONTENT, Value::Null));
    assert_eq!(
        asked,
        (
            StatusCode::OK,
            json!({"key": "access-100", "state": "open"})
        )
    );
    assert_eq!(
        asked_again,
        (
            StatusCode::OK,
            json!({"key": "access-100", "state": "open"})
        )
    );
    assert_eq!(
        registered,
        (
            StatusCode::OK,
            json!({"commands": [{"name": "status", "about": "how the mirror is"}]})
        )
    );
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        said,
        json!({"said": [{"id": answer_id, "answer": {"key": "access-100", "answer": "Let in"}}]})
    );
    assert_eq!(forgotten.0, StatusCode::NO_CONTENT);
    assert_eq!(forgotten_again.0, StatusCode::NO_CONTENT);
    assert_eq!(left, (StatusCode::OK, json!({"said": []})));
    assert_eq!(
        commanded["said"][0]["command"],
        json!({"name": "status", "words": "now"})
    );
    assert_eq!(stranger.0, StatusCode::UNAUTHORIZED);

    assert_eq!(
        *chat.told.lock().unwrap(),
        ["shopper: Dubizzle answers again"]
    );
    assert_eq!(
        *chat.shown.lock().unwrap(),
        ["John Doe asks to use the shopper"]
    );
    assert_eq!(
        *chat.settled.lock().unwrap(),
        [(
            "John Doe asks to use the shopper".to_owned(),
            Some("Let in".to_owned())
        )]
    );
    assert_eq!(
        *chat.acknowledged.lock().unwrap(),
        [("press-1".to_owned(), None)]
    );
}
