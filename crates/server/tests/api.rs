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
use docgen_server::Config;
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
        template_dir: None,
    }
}

fn app(converters: Router, config: Config) -> axum::Router {
    docgen_server::app(converters, config).unwrap()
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

// ---------- stored templates ----------

/// A fresh, empty folder under the system temp folder.
fn store_dir(name: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("docgen-store-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn stored_app(dir: &std::path::Path) -> axum::Router {
    app(
        Router::default(),
        Config {
            template_dir: Some(dir.to_path_buf()),
            ..config()
        },
    )
}

fn greeting(word: &str) -> Vec<u8> {
    docx(&format!(
        "<w:p><w:r><w:t>{word} {{{{name}}}}</w:t></w:r></w:p>"
    ))
}

fn document_xml(docx: Vec<u8>) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    xml
}

fn send(method: &str, path: &str, body: Option<&Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(path);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap()
}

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
    assert_eq!(reply.header("x-docgen-template"), "greeting@2");
    assert!(document_xml(reply.body).contains("Kính gửi An"));
    let body = json!({"template": {"id": "greeting", "version": 1}, "data": {"name": "An"}});
    let reply = call(router(), post_json("/v1/render", &body)).await;
    assert_eq!(reply.header("x-docgen-template"), "greeting@1");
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

// ---------- OpenAPI ----------

/// Every route the app serves, as `METHOD /path` (axum cannot list them).
const ROUTES: &[&str] = &[
    "get /healthz",
    "get /openapi.json",
    "post /v1/render",
    "post /v1/lint",
    "post /v1/schema",
    "get /v1/templates",
    "post /v1/templates",
    "get /v1/templates/{id}",
    "put /v1/templates/{id}",
    "delete /v1/templates/{id}",
    "get /v1/templates/{id}/schema",
    "get /v1/templates/{id}/file",
];

#[tokio::test]
async fn openapi_describes_every_route_and_is_served() {
    let spec: Value = serde_json::from_str(docgen_server::OPENAPI).unwrap();
    assert_eq!(spec["openapi"], "3.1.0");
    let mut described = Vec::new();
    for (path, item) in spec["paths"].as_object().unwrap() {
        for method in ["get", "post", "put", "delete", "patch"] {
            if item.get(method).is_some() {
                described.push(format!("{method} {path}"));
            }
        }
    }
    let mut expected: Vec<String> = ROUTES.iter().map(|r| r.to_string()).collect();
    described.sort();
    expected.sort();
    assert_eq!(described, expected);
    // Each route answers something other than 404/405 for "no such route".
    let dir = store_dir("routes");
    for route in ROUTES {
        let (method, path) = route.split_once(' ').unwrap();
        let path = path.replace("{id}", "x");
        let request = Request::builder()
            .method(method.to_uppercase().as_str())
            .uri(&path)
            .body(Body::empty())
            .unwrap();
        let reply = call(stored_app(&dir), request).await;
        let unrouted = reply.status == StatusCode::METHOD_NOT_ALLOWED
            || (reply.status == StatusCode::NOT_FOUND && reply.body.is_empty());
        assert!(!unrouted, "{route}: {}", reply.status);
    }
    // Every $ref points at a schema that exists.
    let text = docgen_server::OPENAPI;
    for part in text.split("\"#/components/schemas/").skip(1) {
        let name = &part[..part.find('"').unwrap()];
        assert!(
            spec["components"]["schemas"][name].is_object(),
            "missing schema {name}"
        );
    }
    let served = call(stored_app(&dir), send("GET", "/openapi.json", None)).await;
    assert_eq!(served.json(), spec);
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
