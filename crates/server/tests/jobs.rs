//! Batch jobs: `/v1/jobs` (ADR 0006).

mod common;

use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::post;
use bloomcast_convert::Router;
use bloomcast_server::Config;
use common::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

/// Polls the job until it is done.
async fn finished(app: &axum::Router, id: &str) -> Value {
    for _ in 0..500 {
        let status = call(app.clone(), get(&format!("/v1/jobs/{id}")))
            .await
            .json();
        if status["status"] == "done" {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("job {id} did not finish");
}

fn job(items: Value) -> Value {
    json!({"template": {"inline": hello()}, "items": items, "options": {"strict": true}})
}

#[tokio::test]
async fn a_job_renders_every_item_and_keeps_going_past_a_failure() {
    let app = app(Router::default(), config());
    let accepted = call(
        app.clone(),
        post_json(
            "/v1/jobs",
            &job(json!([{"name": "An"}, {}, {"name": "Bình"}])),
        ),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED);
    let id = accepted.json()["id"].as_str().unwrap().to_string();
    assert_eq!(accepted.header("location"), format!("/v1/jobs/{id}"));

    let status = finished(&app, &id).await;
    assert_eq!(
        (
            status["total"].as_u64(),
            status["succeeded"].as_u64(),
            status["failed"].as_u64()
        ),
        (Some(3), Some(2), Some(1))
    );
    assert_eq!(status["items"][1]["error"]["code"], "E011");
    assert_eq!(status["items"][0]["engine"], "bloomcast");

    let first = call(app.clone(), get(&format!("/v1/jobs/{id}/items/0"))).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.header("content-type"), DOCX_TYPE);
    assert!(document_xml(first.body).contains("Xin chào An"));
    let failed = call(app.clone(), get(&format!("/v1/jobs/{id}/items/1"))).await;
    assert_eq!(failed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(failed.json()["code"], "E011");
    let missing = call(app.clone(), get(&format!("/v1/jobs/{id}/items/3"))).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    let result = call(app.clone(), get(&format!("/v1/jobs/{id}/result"))).await;
    assert_eq!(result.header("content-type"), "application/zip");
    let mut archive = zip::ZipArchive::new(Cursor::new(result.body)).unwrap();
    let mut names: Vec<String> = archive
        .file_names()
        .map(|n| n.unwrap().into_owned())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["0.docx", "2.docx", "job.json"]);
    let mut second = Vec::new();
    std::io::Read::read_to_end(&mut archive.by_name("2.docx").unwrap(), &mut second).unwrap();
    assert!(document_xml(second).contains("Xin chào Bình"));

    let deleted = call(app.clone(), send("DELETE", &format!("/v1/jobs/{id}"), None)).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let gone = call(app.clone(), get(&format!("/v1/jobs/{id}"))).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_job_is_refused_before_any_work_when_the_request_is_wrong() {
    let app = app(
        Router::default(),
        Config {
            max_job_items: 2,
            ..config()
        },
    );
    let broken = json!({"template": {"inline": b64(&docx("<w:p><w:r><w:t>{{#each x}}</w:t></w:r></w:p>"))}, "items": [{}]});
    let cases = [
        (broken, StatusCode::UNPROCESSABLE_ENTITY, "E002"),
        (job(json!([])), StatusCode::BAD_REQUEST, "BAD_REQUEST"),
        (
            job(json!([{}, {}, {}])),
            StatusCode::BAD_REQUEST,
            "BAD_REQUEST",
        ),
        (
            json!({"template": {"inline": hello()}, "items": [{}], "output": "pdf"}),
            StatusCode::NOT_IMPLEMENTED,
            "PDF_UNAVAILABLE",
        ),
        // Webhooks are off until the operator allows hosts.
        (
            json!({"template": {"inline": hello()}, "items": [{}], "webhook": "http://127.0.0.1:9/hook"}),
            StatusCode::BAD_REQUEST,
            "BAD_REQUEST",
        ),
    ];
    for (body, status, code) in cases {
        let reply = call(app.clone(), post_json("/v1/jobs", &body)).await;
        assert_eq!(reply.status, status, "{body}");
        assert_eq!(reply.json()["code"], code, "{body}");
    }
    let unknown = call(app.clone(), get("/v1/jobs/0123456789abcdef")).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_server_keeps_a_bounded_number_of_jobs() {
    let app = app(
        Router::default(),
        Config {
            max_jobs: 1,
            ..config()
        },
    );
    let first = call(
        app.clone(),
        post_json("/v1/jobs", &job(json!([{"name": "An"}]))),
    )
    .await;
    assert_eq!(first.status, StatusCode::ACCEPTED);
    let second = call(
        app.clone(),
        post_json("/v1/jobs", &job(json!([{"name": "An"}]))),
    )
    .await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(second.json()["code"], "TOO_MANY_JOBS");
}

#[tokio::test]
async fn a_pdf_job_converts_each_item() {
    let (app, seen) = pdf_app(
        (200, b"%PDF-1.7 fake"),
        Duration::ZERO,
        Duration::from_secs(5),
    )
    .await;
    let body = json!({"template": {"inline": hello()}, "items": [{"name": "An"}, {"name": "Bình"}], "output": "pdf"});
    let accepted = call(app.clone(), post_json("/v1/jobs", &body)).await;
    let id = accepted.json()["id"].as_str().unwrap().to_string();
    let status = finished(&app, &id).await;
    assert_eq!(status["succeeded"], 2);
    assert_eq!(status["items"][1]["engine"], "libreoffice");
    let item = call(app.clone(), get(&format!("/v1/jobs/{id}/items/1"))).await;
    assert_eq!(item.header("content-type"), "application/pdf");
    assert_eq!(item.body, b"%PDF-1.7 fake");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> String {
    let mut block = [0u8; 64];
    block[..key.len()].copy_from_slice(key);
    let inner = Sha256::new()
        .chain_update(block.map(|b| b ^ 0x36))
        .chain_update(message)
        .finalize();
    Sha256::new()
        .chain_update(block.map(|b| b ^ 0x5c))
        .chain_update(inner)
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[tokio::test]
async fn a_finished_job_calls_its_signed_webhook() {
    let calls: Arc<Mutex<Vec<(HeaderMap, Bytes)>>> = Arc::default();
    let recorder = Arc::clone(&calls);
    let hook = axum::Router::new().route(
        "/hook",
        post(move |headers: HeaderMap, body: Bytes| {
            let recorder = Arc::clone(&recorder);
            async move {
                recorder.lock().unwrap().push((headers, body));
                StatusCode::NO_CONTENT
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let receiver = listener.local_addr().unwrap();
    let url = format!("http://{receiver}/hook");
    tokio::spawn(async move { axum::serve(listener, hook).await.unwrap() });

    // A loopback receiver is allowed because it is listed as an IP literal,
    // with its port.
    let app = app(
        Router::default(),
        Config {
            webhook_hosts: vec![receiver.to_string()],
            webhook_secret: Some("s3cret".to_string()),
            ..config()
        },
    );
    let body = json!({"template": {"inline": hello()}, "items": [{"name": "An"}], "webhook": url});
    let accepted = call(app.clone(), post_json("/v1/jobs", &body)).await;
    assert_eq!(
        accepted.status,
        StatusCode::ACCEPTED,
        "{}",
        String::from_utf8_lossy(&accepted.body)
    );
    let id = accepted.json()["id"].as_str().unwrap().to_string();
    finished(&app, &id).await;
    for _ in 0..500 {
        if !calls.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (headers, body) = calls
        .lock()
        .unwrap()
        .first()
        .cloned()
        .expect("webhook called");
    let sent: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sent["id"], id.as_str());
    assert_eq!(sent["status"], "done");
    assert_eq!(headers["x-bloomcast-job"], id.as_str());
    assert_eq!(
        headers["x-bloomcast-signature"].to_str().unwrap(),
        format!("sha256={}", hmac_sha256(b"s3cret", &body))
    );
    // The job records the delivery.
    let mut delivered = Value::Null;
    for _ in 0..100 {
        delivered = call(app.clone(), get(&format!("/v1/jobs/{id}")))
            .await
            .json()["webhook"]
            .clone();
        if delivered["status"] == "delivered" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(delivered, json!({"status": "delivered", "attempts": 1}));

    let other_host =
        json!({"template": {"inline": hello()}, "items": [{}], "webhook": "http://10.0.0.1/hook"});
    let refused = call(app.clone(), post_json("/v1/jobs", &other_host)).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let other_port = json!({"template": {"inline": hello()}, "items": [{}], "webhook": format!("http://127.0.0.1:{}/hook", receiver.port().wrapping_add(1))});
    let refused = call(app.clone(), post_json("/v1/jobs", &other_port)).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_host_name_resolving_to_loopback_gets_no_webhook() {
    let calls: Arc<Mutex<u32>> = Arc::default();
    let recorder = Arc::clone(&calls);
    let hook = axum::Router::new().route(
        "/hook",
        post(move || {
            let recorder = Arc::clone(&recorder);
            async move {
                *recorder.lock().unwrap() += 1;
                StatusCode::NO_CONTENT
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, hook).await.unwrap() });

    // Allowed by name, but `localhost` resolves to a loopback address.
    let app = app(
        Router::default(),
        Config {
            webhook_hosts: vec![format!("localhost:{port}")],
            ..config()
        },
    );
    let url = format!("http://localhost:{port}/hook");
    let body = json!({"template": {"inline": hello()}, "items": [{"name": "An"}], "webhook": url});
    let accepted = call(app.clone(), post_json("/v1/jobs", &body)).await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED);
    let id = accepted.json()["id"].as_str().unwrap().to_string();
    finished(&app, &id).await;
    let mut webhook = Value::Null;
    for _ in 0..200 {
        webhook = call(app.clone(), get(&format!("/v1/jobs/{id}")))
            .await
            .json()["webhook"]
            .clone();
        if webhook["status"] == "failed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Refused at once, without retries, and never sent.
    assert_eq!(webhook["status"], "failed", "{webhook}");
    assert_eq!(webhook["attempts"], 1);
    assert!(
        webhook["error"].as_str().unwrap().contains("loopback"),
        "{webhook}"
    );
    assert_eq!(*calls.lock().unwrap(), 0);
}

#[tokio::test]
async fn results_past_the_memory_budget_fail_and_block_new_jobs() {
    let app = app(
        Router::default(),
        Config {
            // Room for exactly one rendered document.
            max_job_bytes: hello_size().await,
            ..config()
        },
    );
    let accepted = call(
        app.clone(),
        post_json("/v1/jobs", &job(json!([{"name": "An"}, {"name": "An"}]))),
    )
    .await;
    let id = accepted.json()["id"].as_str().unwrap().to_string();
    let status = finished(&app, &id).await;
    assert_eq!(status["succeeded"], 1);
    assert_eq!(status["items"][1]["error"]["code"], "JOBS_MEMORY_FULL");
    let item = call(app.clone(), get(&format!("/v1/jobs/{id}/items/1"))).await;
    assert_eq!(item.status, StatusCode::TOO_MANY_REQUESTS);

    let full = call(
        app.clone(),
        post_json("/v1/jobs", &job(json!([{"name": "An"}]))),
    )
    .await;
    assert_eq!(full.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(full.json()["code"], "JOBS_MEMORY_FULL");
    // Deleting the job frees its bytes.
    call(app.clone(), send("DELETE", &format!("/v1/jobs/{id}"), None)).await;
    let again = call(
        app.clone(),
        post_json("/v1/jobs", &job(json!([{"name": "An"}]))),
    )
    .await;
    assert_eq!(again.status, StatusCode::ACCEPTED);
}

/// Bytes of `hello()` rendered with `{"name": "An"}`.
async fn hello_size() -> usize {
    render(json!({"template": {"inline": hello()}, "data": {"name": "An"}}))
        .await
        .body
        .len()
}
