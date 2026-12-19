//! bloomcast-server: Stored, versioned templates and sub-templates from the store.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bloomcast_convert::Router;
use serde_json::json;

use common::{
    DOCX_TYPE, app, b64, call, config, document_xml, docx, greeting, hello, post_json, send,
    store_dir, stored_app,
};

#[tokio::test]
async fn stored_templates_have_versions_and_render_by_id() {
    let dir = store_dir("versions");
    let router = || stored_app(&dir);
    let v1 = greeting("Xin chào");
    let upload = json!({"id": "greeting", "inline": b64(&v1)});
    let reply = call(router(), send("POST", "/v1/templates", Some(&upload))).await;
    assert_eq!(
        reply.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let created = reply.json();
    assert_eq!(reply.header("location"), "/v1/templates/greeting");
    assert_eq!(
        (created["id"].as_str(), created["version"].as_u64()),
        (Some("greeting"), Some(1))
    );
    assert_eq!(created["unchanged"], false);
    assert_eq!(created["size"], v1.len());
    assert_eq!(created["sha256"].as_str().unwrap().len(), 64);
    assert!(created["created"].as_str().unwrap().ends_with('Z'));
    assert_eq!(created["lint"]["ok"], true);
    assert!(created["schema"]["properties"]["name"].is_object());

    // The id is taken; the same bytes again store nothing; new bytes do.
    let again = call(router(), send("POST", "/v1/templates", Some(&upload))).await;
    assert_eq!(
        (again.status, again.json()["code"].as_str()),
        (StatusCode::CONFLICT, Some("CONFLICT"))
    );
    let same = json!({"inline": b64(&v1)});
    let reply = call(router(), send("PUT", "/v1/templates/greeting", Some(&same))).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        (
            reply.json()["version"].as_u64(),
            reply.json()["unchanged"].as_bool()
        ),
        (Some(1), Some(true))
    );
    let v2 = json!({"inline": b64(&greeting("Kính gửi"))});
    let reply = call(router(), send("PUT", "/v1/templates/greeting", Some(&v2))).await;
    assert_eq!(
        (reply.status, reply.json()["version"].as_u64()),
        (StatusCode::CREATED, Some(2))
    );

    let info = call(router(), send("GET", "/v1/templates/greeting", None))
        .await
        .json();
    assert_eq!(info["latest"], 2);
    let versions: Vec<u64> = info["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version"].as_u64().unwrap())
        .collect();
    assert_eq!(versions, [1, 2]);
    let listed = call(router(), send("GET", "/v1/templates", None))
        .await
        .json();
    assert_eq!(listed["templates"][0]["id"], "greeting");
    assert_eq!(listed["templates"][0]["latest"]["version"], 2);

    // Render the latest, then version 1; lint and schema by id too.
    let body = json!({"template": {"id": "greeting"}, "data": {"name": "An"}});
    let reply = call(router(), post_json("/v1/render", &body)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-bloomcast-template"), "greeting@2");
    assert!(document_xml(reply.body).contains("Kính gửi An"));
    let body = json!({"template": {"id": "greeting", "version": 1}, "data": {"name": "An"}});
    let reply = call(router(), post_json("/v1/render", &body)).await;
    assert_eq!(reply.header("x-bloomcast-template"), "greeting@1");
    assert!(document_xml(reply.body).contains("Xin chào An"));
    let lint = json!({"template": {"id": "greeting"}, "data": {}});
    let report = call(router(), post_json("/v1/lint", &lint)).await.json();
    assert!(
        report["warnings"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("/name")
    );
    let schema = call(
        router(),
        send("GET", "/v1/templates/greeting/schema?version=1", None),
    )
    .await;
    assert_eq!(schema.json()["required"], json!(["name"]));
    let file = call(
        router(),
        send("GET", "/v1/templates/greeting/file?version=1", None),
    )
    .await;
    assert_eq!(file.body, v1);
    assert_eq!(file.header("content-type"), DOCX_TYPE);
    assert!(
        file.header("content-disposition")
            .contains("greeting-v1.docx")
    );

    // Unknown versions and ids are 404; delete removes every version.
    let body = json!({"template": {"id": "greeting", "version": 9}});
    assert_eq!(
        call(router(), post_json("/v1/render", &body)).await.status,
        StatusCode::NOT_FOUND
    );
    let reply = call(router(), send("DELETE", "/v1/templates/greeting", None)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    for (method, path) in [
        ("GET", "/v1/templates/greeting"),
        ("DELETE", "/v1/templates/greeting"),
        ("PUT", "/v1/templates/greeting"),
    ] {
        let reply = call(
            router(),
            send(method, path, (method == "PUT").then_some(&same)),
        )
        .await;
        assert_eq!(
            (reply.status, reply.json()["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("NOT_FOUND")),
            "{method} {path}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn uploads_are_checked_and_kept_across_restarts() {
    let dir = store_dir("checks");
    // A template with errors is refused and not stored.
    let broken =
        json!({"id": "broken", "inline": b64(&docx("<w:p><w:r><w:t>{{#if a}}</w:t></w:r></w:p>"))});
    let reply = call(
        stored_app(&dir),
        send("POST", "/v1/templates", Some(&broken)),
    )
    .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        reply.json()["errors"]
            .as_array()
            .is_some_and(|e| !e.is_empty())
    );
    let reply = call(stored_app(&dir), send("GET", "/v1/templates/broken", None)).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    // Ids are names, not paths.
    for id in ["../escape", ".hidden", "a b"] {
        let body = json!({"id": id, "inline": b64(&greeting("Hi"))});
        let reply = call(stored_app(&dir), send("POST", "/v1/templates", Some(&body))).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{id}");
    }
    let reply = call(
        stored_app(&dir),
        send("GET", "/v1/templates/..%2Fescape", None),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    // Without an id, one is made from the content.
    let body = json!({"inline": b64(&greeting("Hi"))});
    let reply = call(stored_app(&dir), send("POST", "/v1/templates", Some(&body))).await;
    let id = reply.json()["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("t-") && id.len() == 14, "{id}");
    // A new server on the same folder sees it.
    let render = json!({"template": {"id": id}, "data": {"name": "An"}});
    let reply = call(stored_app(&dir), post_json("/v1/render", &render)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(document_xml(reply.body).contains("Hi An"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn template_storage_is_501_when_not_configured() {
    for request in [
        send("GET", "/v1/templates", None),
        send(
            "POST",
            "/v1/templates",
            Some(&json!({"id": "x", "inline": hello()})),
        ),
        post_json("/v1/render", &json!({"template": {"id": "x"}})),
    ] {
        let reply = call(app(Router::default(), config()), request).await;
        assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(reply.json()["code"], "STORE_UNAVAILABLE");
    }
}

#[tokio::test]
async fn multipart_uploads_and_renders_by_id() {
    let dir = store_dir("multipart");
    let multipart = |fields: &[(&str, Option<&str>, &[u8])]| {
        let boundary = "QwE";
        let mut body = Vec::new();
        for (name, file, bytes) in fields {
            let disposition = match file {
                Some(f) => format!("form-data; name=\"{name}\"; filename=\"{f}\""),
                None => format!("form-data; name=\"{name}\""),
            };
            body.extend_from_slice(
                format!("--{boundary}\r\nContent-Disposition: {disposition}\r\n\r\n").as_bytes(),
            );
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        (format!("multipart/form-data; boundary={boundary}"), body)
    };
    let template = greeting("Chào");
    let (content_type, body) = multipart(&[
        ("id", None, b"letter"),
        ("template", Some("t.docx"), &template),
    ]);
    let request = Request::post("/v1/templates")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    assert_eq!(
        call(stored_app(&dir), request).await.status,
        StatusCode::CREATED
    );
    let (content_type, body) = multipart(&[
        ("template_id", None, b"letter"),
        ("template_version", None, b"1"),
        ("data", None, r#"{"name": "Bình"}"#.as_bytes()),
    ]);
    let request = Request::post("/v1/render")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let reply = call(stored_app(&dir), request).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert!(document_xml(reply.body).contains("Chào Bình"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn sub_templates_come_from_the_store_and_stay_current() {
    let dir = store_dir("partials");
    let router = stored_app(&dir);
    let put = |id: &str, word: &str| json!({"id": id, "inline": b64(&greeting(word))});
    let reply = call(
        router.clone(),
        send("POST", "/v1/templates", Some(&put("terms", "Terms for"))),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED);
    let main =
        docx("<w:p><w:r><w:t>Top</w:t></w:r></w:p><w:p><w:r><w:t>{{> terms}}</w:t></w:r></w:p>");
    let upload = json!({"id": "contract", "inline": b64(&main)});
    let reply = call(router.clone(), send("POST", "/v1/templates", Some(&upload))).await;
    assert_eq!(
        reply.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert!(reply.json()["schema"]["properties"]["name"].is_object());

    let job = json!({"template": {"id": "contract"}, "data": {"name": "Ann"}});
    let reply = call(router.clone(), post_json("/v1/render", &job)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(document_xml(reply.body).contains("Terms for Ann"));

    // A new version of the sub-template shows up without re-uploading the
    // main one, although the compiled main template is cached.
    let v2 = json!({"inline": b64(&greeting("Rules for"))});
    let reply = call(
        router.clone(),
        send("PUT", "/v1/templates/terms", Some(&v2)),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED);
    let reply = call(router.clone(), post_json("/v1/render", &job)).await;
    let xml = document_xml(reply.body);
    assert!(
        xml.contains("Rules for Ann") && !xml.contains("Terms for"),
        "{xml}"
    );

    // Deleting it makes the main template fail with E012.
    let reply = call(router.clone(), send("DELETE", "/v1/templates/terms", None)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let reply = call(router.clone(), post_json("/v1/render", &job)).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(reply.json().to_string().contains("E012"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn stored_files_come_back_with_the_type_of_their_package() {
    let dir = store_dir("kinds");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let cases = [
        (
            "sheet",
            "spreadsheet-report/template.xlsx",
            "spreadsheet",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "sheet-v1.xlsx",
        ),
        (
            "deck",
            "presentation-slides/template.pptx",
            "presentation",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "deck-v1.pptx",
        ),
    ];
    for (id, file, kind, content_type, name) in cases {
        let bytes = std::fs::read(fixtures.join(file)).unwrap();
        let upload = json!({"id": id, "inline": b64(&bytes)});
        let created = call(
            stored_app(&dir),
            send("POST", "/v1/templates", Some(&upload)),
        )
        .await;
        assert_eq!(created.status, StatusCode::CREATED, "{id}");
        assert_eq!(created.json()["kind"], kind);
        let path = format!("/v1/templates/{id}/file");
        let reply = call(stored_app(&dir), send("GET", &path, None)).await;
        assert_eq!(reply.header("content-type"), content_type);
        assert!(reply.header("content-disposition").contains(name));
        // Metadata written before the kind was recorded: read from the package.
        let meta = dir.join(id).join("1.json");
        let mut info: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&meta).unwrap()).unwrap();
        info.as_object_mut().unwrap().remove("kind");
        std::fs::write(&meta, info.to_string()).unwrap();
        let reply = call(stored_app(&dir), send("GET", &path, None)).await;
        assert_eq!(
            reply.header("content-type"),
            content_type,
            "{id} without kind"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_cached_stored_template_is_not_read_from_disk_again() {
    let dir = store_dir("cached");
    let router = stored_app(&dir);
    let upload = json!({"id": "greeting", "inline": b64(&greeting("Chào"))});
    let created = call(router.clone(), send("POST", "/v1/templates", Some(&upload))).await;
    assert_eq!(created.status, StatusCode::CREATED);
    let body = json!({"template": {"id": "greeting"}, "data": {"name": "An"}});
    let first = call(router.clone(), post_json("/v1/render", &body)).await;
    assert_eq!(first.status, StatusCode::OK);
    // Only the metadata is read while the compiled template is cached.
    std::fs::remove_file(dir.join("greeting").join("1.docx")).unwrap();
    let again = call(router.clone(), post_json("/v1/render", &body)).await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(document_xml(again.body).contains("Chào An"));
    let lint = call(router.clone(), post_json("/v1/lint", &body)).await;
    assert_eq!(lint.json()["ok"], true);
    // A cache miss (another locale) needs the file, which is gone.
    let other = json!({"template": {"id": "greeting"}, "data": {}, "options": {"locale": "en-US"}});
    let missed = call(router, post_json("/v1/render", &other)).await;
    assert_eq!(missed.status, StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(&dir);
}
