//! bloomcast-server: Rendering to DOCX and PDF over HTTP, and the health check.

mod common;

use std::io::Cursor;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bloomcast_convert::Router;
use bloomcast_server::Config;
use serde_json::json;

use common::{DOCX_TYPE, app, b64, call, config, docx, hello, pdf_app, post_json, render};

#[tokio::test]
async fn healthz_reports_pdf_backends() {
    let reply = call(
        app(Router::default(), config()),
        Request::get("/healthz").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!({"status": "ok", "pdf": []}));
}

// ---------- render: DOCX ----------

#[tokio::test]
async fn renders_an_inline_template_to_docx() {
    let reply = render(json!({"template": {"inline": hello()}, "data": {"name": "An"}})).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(reply.header("content-type"), DOCX_TYPE);
    assert_eq!(reply.header("x-bloomcast-engine"), "bloomcast");
    assert_eq!(reply.header("x-bloomcast-warnings"), "0");
    assert!(
        reply
            .header("content-disposition")
            .contains("document.docx")
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(reply.body)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    assert!(xml.contains("Xin chào An"), "{xml}");
}

#[tokio::test]
async fn renders_a_presentation_to_pptx() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/presentation-slides");
    let template = std::fs::read(root.join("template.pptx")).unwrap();
    let data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("data.json")).unwrap()).unwrap();
    let reply = render(json!({"template": {"inline": b64(&template)}, "data": data})).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(
        reply.header("content-type"),
        "application/vnd.openxmlformats-officedocument.presentationml.presentation"
    );
    assert!(
        reply
            .header("content-disposition")
            .contains("document.pptx")
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(reply.body)).unwrap();
    assert!(archive.by_name("ppt/presentation.xml").is_ok());
}

#[tokio::test]
async fn data_warnings_are_counted_in_headers() {
    let reply = render(json!({"template": {"inline": hello()}})).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-bloomcast-warnings"), "1");
    assert_eq!(reply.header("x-bloomcast-warning-codes"), "W101");
}

#[tokio::test]
async fn template_and_strict_data_errors_are_422_with_locations() {
    let reply =
        render(json!({"template": {"inline": hello()}, "data": {}, "options": {"strict": true}}))
            .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    let body = reply.json();
    assert_eq!(body["code"], "E011");
    assert_eq!(body["errors"][0]["code"], "E011");
    assert_eq!(body["errors"][0]["location"]["part"], "word/document.xml");

    let broken = b64(&docx("<w:p/><w:p><w:r><w:t>{{ a b }}</w:t></w:r></w:p>"));
    let body = render(json!({"template": {"inline": broken}})).await.json();
    assert_eq!(body["code"], "E001");
    assert_eq!(body["errors"][0]["location"]["paragraph"], 2);

    let reply = render(json!({"template": {"inline": b64(b"not a docx")}})).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json()["code"], "E006");

    let reply = render(json!({"template": {"inline": hello()}, "options": {"locale": "xx"}})).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json()["code"], "E010");
}

#[tokio::test]
async fn malformed_requests_are_400() {
    let cases = [
        json!({"data": {}}),
        json!({"template": {"inline": "!!not base64!!"}}),
        json!({"template": {"inline": hello()}, "output": "xlsx"}),
        json!({"template": {"inline": hello()}, "options": {"colour": "red"}}),
        json!({"template": {"version": 3}}),
        json!({"template": {"id": "x", "inline": hello()}}),
    ];
    for case in cases {
        let reply = render(case.clone()).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{case}");
        assert_eq!(reply.json()["code"], "BAD_REQUEST", "{case}");
        assert!(!reply.json()["message"].as_str().unwrap().is_empty());
    }
    let raw = Request::post("/v1/render")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{oops"))
        .unwrap();
    assert_eq!(
        call(app(Router::default(), config()), raw).await.status,
        StatusCode::BAD_REQUEST
    );
    let text = Request::post("/v1/render")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("hi"))
        .unwrap();
    assert_eq!(
        call(app(Router::default(), config()), text).await.status,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
}

#[tokio::test]
async fn bodies_over_the_limit_are_413() {
    let router = app(
        Router::default(),
        Config {
            max_body_bytes: 1000,
            ..config()
        },
    );
    let big = json!({"template": {"inline": "A".repeat(5000)}});
    let reply = call(router, post_json("/v1/render", &big)).await;
    assert_eq!(reply.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(reply.json()["code"], "TOO_LARGE");
}

#[tokio::test]
async fn renders_from_multipart() {
    let boundary = "XyZ";
    let mut body = Vec::new();
    let mut field = |name: &str, file: Option<&str>, bytes: &[u8]| {
        let disposition = match file {
            Some(f) => format!("form-data; name=\"{name}\"; filename=\"{f}\""),
            None => format!("form-data; name=\"{name}\""),
        };
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: {disposition}\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    };
    let template = docx("<w:p><w:r><w:t>Xin chào {{name}}</w:t></w:r></w:p>");
    field("template", Some("t.docx"), &template);
    field("data", None, br#"{"name": "Binh"}"#);
    field("options", None, br#"{"strict": true}"#);
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let request = Request::post("/v1/render")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let reply = call(app(Router::default(), config()), request).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert!(reply.body.starts_with(b"PK"));
}

// ---------- render: PDF ----------

#[tokio::test]
async fn pdf_goes_through_the_converter() {
    let (router, seen) = pdf_app(
        (200, b"%PDF-1.7 fake"),
        Duration::ZERO,
        Duration::from_secs(5),
    )
    .await;
    let reply = call(
        router,
        post_json(
            "/v1/render",
            &json!({"template": {"inline": hello()}, "data": {"name": "An"}, "output": "pdf"}),
        ),
    )
    .await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(reply.header("content-type"), "application/pdf");
    assert_eq!(reply.header("x-bloomcast-engine"), "libreoffice");
    assert!(reply.header("content-disposition").contains("document.pdf"));
    assert_eq!(reply.body, b"%PDF-1.7 fake");
    assert_eq!(*seen.lock().unwrap(), ["files=document.docx:PK"]);
}

#[tokio::test]
async fn pdfa_asks_the_converter_for_pdf_a() {
    let (router, seen) = pdf_app(
        (200, b"%PDF-1.7 fake"),
        Duration::ZERO,
        Duration::from_secs(5),
    )
    .await;
    let reply = call(
        router,
        post_json(
            "/v1/render",
            &json!({"template": {"inline": hello()}, "data": {"name": "An"}, "output": "pdfa"}),
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(
        seen.lock().unwrap().iter().any(|f| f == "pdfa=:PD"),
        "{:?}",
        seen.lock().unwrap()
    );
}

#[tokio::test]
async fn pdf_problems_map_to_501_400_502_504() {
    let request = json!({"template": {"inline": hello()}, "data": {"name": "An"}, "output": "pdf"});
    let reply = render(request.clone()).await;
    assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(reply.json()["code"], "PDF_UNAVAILABLE");

    let (router, _) = pdf_app((200, b"%PDF"), Duration::ZERO, Duration::from_secs(5)).await;
    let typst =
        json!({"template": {"inline": hello()}, "output": "pdf", "options": {"engine": "typst"}});
    let reply = call(router, post_json("/v1/render", &typst)).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert!(reply.json()["message"].as_str().unwrap().contains("typst"));

    let (router, _) = pdf_app(
        (500, b"LibreOffice crashed"),
        Duration::ZERO,
        Duration::from_secs(5),
    )
    .await;
    let reply = call(router, post_json("/v1/render", &request)).await;
    assert_eq!(reply.status, StatusCode::BAD_GATEWAY);
    assert_eq!(reply.json()["code"], "CONVERTER_FAILED");
    assert!(
        reply.json()["message"]
            .as_str()
            .unwrap()
            .contains("LibreOffice crashed")
    );

    let (router, _) = pdf_app(
        (200, b"%PDF"),
        Duration::from_secs(3),
        Duration::from_millis(300),
    )
    .await;
    let reply = call(router, post_json("/v1/render", &request)).await;
    assert_eq!(reply.status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(reply.json()["code"], "TIMEOUT");
}
