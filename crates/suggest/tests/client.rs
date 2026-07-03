use protocol::RecentMessage;
use suggest::{generate, judge, list_models, Endpoint};
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn ep(server: &MockServer, model: &str) -> Endpoint {
    Endpoint { base_url: server.uri(), model: model.into(), api_key: String::new() }
}

fn chat_response(content: &str) -> serde_json::Value {
    serde_json::json!({ "choices": [ { "message": { "role": "assistant", "content": content } } ] })
}

#[tokio::test]
async fn generate_happy_path_parses_suggestions() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .and(body_partial_json(serde_json::json!({ "model": "m1", "temperature": 0.4 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response(r#"["commit it", "not yet"]"#)))
        .mount(&server).await;
    let out = generate(&ep(&server, "m1"),
        &[RecentMessage { role: "assistant".into(), text: "Want me to commit?".into() }], &[]).await.unwrap();
    assert_eq!(out.replies, vec!["commit it", "not yet"]);
}

#[tokio::test]
async fn generate_resolves_empty_model_via_models_endpoint() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [ { "id": "first-model" }, { "id": "second" } ]
        })))
        .mount(&server).await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .and(body_partial_json(serde_json::json!({ "model": "first-model" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response(r#"["ok"]"#)))
        .mount(&server).await;
    let out = generate(&ep(&server, ""),
        &[RecentMessage { role: "assistant".into(), text: "hi".into() }], &[]).await.unwrap();
    assert_eq!(out.replies, vec!["ok"]);
}

#[tokio::test]
async fn generate_maps_http_error_and_unparseable_to_err() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server).await;
    assert!(generate(&ep(&server, "m"), &[], &[]).await.is_err());

    let server2 = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response("no array here")))
        .mount(&server2).await;
    assert!(generate(&ep(&server2, "m"), &[], &[]).await.is_err());
}

#[tokio::test]
async fn connection_refused_is_an_err_not_a_panic() {
    let ep = Endpoint { base_url: "http://127.0.0.1:9".into(), model: "m".into(), api_key: String::new() };
    assert!(generate(&ep, &[], &[]).await.is_err());
}

#[tokio::test]
async fn api_key_is_sent_as_bearer() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/models"))
        .and(header("authorization", "Bearer sk-test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "data": [ { "id": "m" } ] })))
        .mount(&server).await;
    let ep = Endpoint { base_url: server.uri(), model: String::new(), api_key: "sk-test".into() };
    assert_eq!(list_models(&ep).await.unwrap(), vec!["m"]);
}

#[tokio::test]
async fn judge_returns_verdict() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response(
            r#"{"scores": [8, 6], "verdict": "decent"}"#)))
        .mount(&server).await;
    let v = judge(&ep(&server, "g"), &[("s1".into(), vec!["a".into()]), ("s2".into(), vec!["b".into()])]).await.unwrap();
    assert!((v.avg - 7.0).abs() < 0.001);
    assert_eq!(v.verdict, "decent");
}
