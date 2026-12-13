//! HTTP API of docgen-server, called in process (`tower::ServiceExt::oneshot`)
//! with a fake Gotenberg for PDF.

use std::io::{Cursor, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use base64::Engine as _;
use docgen_convert::{Gotenberg, Router};
use docgen_server::{Config, app};
use serde_json::{Value, json};
use tower::ServiceExt;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

fn docx(body: &str) -> Vec<u8> {
    let entries = [
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#.to_string()),
        ("_rels/.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#)),
        ("word/document.xml", format!(r#"<w:document xmlns:w="{W}"><w:body>{body}</w:body></w:document>"#)),
    ];
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn hello() -> String {
    b64(&docx("<w:p><w:r><w:t>Xin chào {{name}}</w:t></w:r></w:p>"))
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn config() -> Config {
    Config {
        max_body_bytes: 1024 * 1024,
        timeout: Duration::from_secs(5),
        api_key: None,
    }
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.body)))
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }
}

async fn call(router: axum::Router, request: Request<Body>) -> Reply {
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

fn post_json(path: &str, body: &Value) -> Request<Body> {
    Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn render(body: Value) -> Reply {
    call(
        app(Router::default(), config()),
        post_json("/v1/render", &body),
    )
    .await
}

/// A fake Gotenberg answering `answer` (status, body) after `delay`; returns its URL
/// and the file names it received.
async fn fake_gotenberg(
    answer: (u16, &'static [u8]),
    delay: Duration,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let recorder = Arc::clone(&seen);
    let handler = move |mut form: axum::extract::Multipart| {
        let recorder = Arc::clone(&recorder);
        async move {
            while let Some(field) = form.next_field().await.unwrap() {
                let name = format!(
                    "{}={}",
                    field.name().unwrap_or_default(),
                    field.file_name().unwrap_or_default()
                );
                let bytes = field.bytes().await.unwrap();
                recorder.lock().unwrap().push(format!(
                    "{name}:{}",
                    String::from_utf8_lossy(&bytes[..2.min(bytes.len())])
                ));
            }
            tokio::time::sleep(delay).await;
            (StatusCode::from_u16(answer.0).unwrap(), answer.1)
        }
    };
    let app = axum::Router::new().route("/forms/libreoffice/convert", post(handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, seen)
}

async fn pdf_app(
    answer: (u16, &'static [u8]),
    delay: Duration,
    timeout: Duration,
) -> (axum::Router, Arc<Mutex<Vec<String>>>) {
    let (url, seen) = fake_gotenberg(answer, delay).await;
    let converters = Router::default().with(Arc::new(Gotenberg::new(&url, timeout).unwrap()));
    (
        app(
            converters,
            Config {
                timeout,
                ..config()
            },
        ),
        seen,
    )
}

// ---------- health ----------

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
    assert_eq!(reply.header("x-docgen-engine"), "docgen");
    assert_eq!(reply.header("x-docgen-warnings"), "0");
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
async fn data_warnings_are_counted_in_headers() {
    let reply = render(json!({"template": {"inline": hello()}})).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-docgen-warnings"), "1");
    assert_eq!(reply.header("x-docgen-warning-codes"), "W101");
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
        json!({"template": {"id": "contract", "version": 3}}),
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
    assert_eq!(reply.header("x-docgen-engine"), "libreoffice");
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

// ---------- lint, auth ----------

#[tokio::test]
async fn lint_returns_a_report() {
    let broken = b64(&docx(
        "<w:p><w:r><w:t>{{#each items}}{{ a b }}</w:t></w:r></w:p>",
    ));
    let reply = call(
        app(Router::default(), config()),
        post_json("/v1/lint", &json!({"template": {"inline": broken}})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    let body = reply.json();
    assert_eq!(body["ok"], false);
    assert!(body["errors"].as_array().unwrap().len() >= 2, "{body}");
    let clean = call(
        app(Router::default(), config()),
        post_json("/v1/lint", &json!({"template": {"inline": hello()}})),
    )
    .await
    .json();
    assert_eq!(clean, json!({"ok": true, "errors": [], "warnings": []}));
}

#[tokio::test]
async fn api_key_guards_v1_but_not_healthz() {
    let keyed = || {
        app(
            Router::default(),
            Config {
                api_key: Some("s3cret".to_string()),
                ..config()
            },
        )
    };
    let body = json!({"template": {"inline": hello()}, "data": {"name": "An"}});
    let reply = call(keyed(), post_json("/v1/render", &body)).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reply.json()["code"], "UNAUTHORIZED");
    let mut wrong = post_json("/v1/render", &body);
    wrong
        .headers_mut()
        .insert(header::AUTHORIZATION, "Bearer nope".parse().unwrap());
    assert_eq!(call(keyed(), wrong).await.status, StatusCode::UNAUTHORIZED);
    let mut right = post_json("/v1/render", &body);
    right
        .headers_mut()
        .insert(header::AUTHORIZATION, "Bearer s3cret".parse().unwrap());
    assert_eq!(call(keyed(), right).await.status, StatusCode::OK);
    let health = call(
        keyed(),
        Request::get("/healthz").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(health.status, StatusCode::OK);
}

#[tokio::test]
async fn typst_engine_renders_pdf_in_process() {
    let fonts = docgen_typst::FontSet::from_data(typst_assets::fonts().map(|f| f.to_vec()));
    let converters = Router::default().with(Arc::new(docgen_typst::TypstConverter::new(fonts)));
    let router = app(converters, config());
    let request = json!({
        "template": {"inline": hello()},
        "data": {"name": "An"},
        "output": "pdf",
        "options": {"engine": "typst"},
    });
    let reply = call(router.clone(), post_json("/v1/render", &request)).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(reply.header("x-docgen-engine"), "typst");
    assert!(reply.body.starts_with(b"%PDF"));

    // Outside the subset (an equation): a clear 502 instead of a wrong PDF.
    let list = b64(&docx(
        "<w:p><w:r><w:t>{{name}}</w:t></w:r><m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"/></w:p>",
    ));
    let request = json!({
        "template": {"inline": list},
        "data": {"name": "An"},
        "output": "pdf",
        "options": {"engine": "typst"},
    });
    let reply = call(router, post_json("/v1/render", &request)).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json()["code"], "UNSUPPORTED_BY_ENGINE");
    assert!(
        reply.json()["message"]
            .as_str()
            .unwrap()
            .contains("equations")
    );
}

#[tokio::test]
async fn auto_engine_prefers_typst_and_falls_back_to_libreoffice() {
    let (url, seen) = fake_gotenberg((200, b"%PDF-fake"), Duration::ZERO).await;
    let fonts = docgen_typst::FontSet::from_data(typst_assets::fonts().map(|f| f.to_vec()));
    let converters = Router::default()
        .with(Arc::new(
            Gotenberg::new(&url, Duration::from_secs(10)).unwrap(),
        ))
        .with(Arc::new(docgen_typst::TypstConverter::new(fonts)))
        .auto_order(["typst", "libreoffice"]);
    let router = app(converters, config());

    // Inside Typst's subset: drawn in process, LibreOffice never called.
    let simple = json!({
        "template": {"inline": hello()},
        "data": {"name": "An"},
        "output": "pdf",
    });
    let reply = call(router.clone(), post_json("/v1/render", &simple)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-docgen-engine"), "typst");
    assert_eq!(reply.header("x-docgen-fallback"), "");
    assert!(seen.lock().unwrap().is_empty());

    // Outside it (an equation): LibreOffice takes over, and says why.
    let equation = b64(&docx(
        "<w:p><w:r><w:t>{{name}}</w:t></w:r><m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"/></w:p>",
    ));
    let request = json!({
        "template": {"inline": equation},
        "data": {"name": "An"},
        "output": "pdf",
        "options": {"engine": "auto"},
    });
    let reply = call(router, post_json("/v1/render", &request)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-docgen-engine"), "libreoffice");
    assert!(reply.header("x-docgen-fallback").contains("equations"));
    assert_eq!(reply.body, b"%PDF-fake");
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn lint_checks_data_and_schema_describes_it() {
    let template = b64(&docx(
        "<w:p><w:r><w:t>{{name}} {{total | money}}</w:t></w:r></w:p>",
    ));
    let report = call(
        app(Router::default(), config()),
        post_json(
            "/v1/lint",
            &json!({"template": {"inline": template}, "data": {"total": "n/a"}}),
        ),
    )
    .await
    .json();
    assert_eq!(report["ok"], true, "{report}");
    let codes: Vec<&str> = report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["W101", "W102"], "{report}");
    // Strict mode makes them errors.
    let strict = call(
        app(Router::default(), config()),
        post_json(
            "/v1/lint",
            &json!({"template": {"inline": template}, "data": {}, "options": {"strict": true}}),
        ),
    )
    .await
    .json();
    assert_eq!(strict["ok"], false, "{strict}");

    let schema = call(
        app(Router::default(), config()),
        post_json("/v1/schema", &json!({"template": {"inline": template}})),
    )
    .await;
    assert_eq!(schema.status, StatusCode::OK);
    assert_eq!(schema.json()["required"], json!(["name", "total"]));
    let broken = b64(&docx("<w:p><w:r><w:t>{{ a b }}</w:t></w:r></w:p>"));
    let failed = call(
        app(Router::default(), config()),
        post_json("/v1/schema", &json!({"template": {"inline": broken}})),
    )
    .await;
    assert_eq!(failed.status, StatusCode::UNPROCESSABLE_ENTITY);
}

/// A PDF backend that cannot lay out shapes.
struct NoShapes;

impl docgen_convert::Converter for NoShapes {
    fn name(&self) -> &'static str {
        "typst"
    }

    fn convert(
        &self,
        _input: Vec<u8>,
        _request: docgen_convert::ConvertRequest,
    ) -> docgen_convert::ConvertFuture<'_> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn gaps(&self, _docx: &[u8]) -> Vec<docgen_convert::Gap> {
        vec![docgen_convert::Gap {
            backend: "typst",
            feature: "shapes",
            description: "a shape",
            next: None,
        }]
    }
}

#[tokio::test]
async fn lint_reports_what_pdf_backends_cannot_lay_out() {
    let router = Router::default().with(Arc::new(NoShapes));
    let report = call(
        app(router, config()),
        post_json("/v1/lint", &json!({"template": {"inline": hello()}})),
    )
    .await
    .json();
    assert_eq!(report["ok"], true);
    let w201 = &report["warnings"][0];
    assert_eq!(w201["code"], "W201", "{report}");
    let message = w201["message"].as_str().unwrap();
    assert!(
        message.contains("cannot lay out a shape (shapes)") && message.contains("fails"),
        "{message}"
    );
}
