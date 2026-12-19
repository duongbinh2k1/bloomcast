//! Helpers shared by the bloomcast-server HTTP tests: the app called in process
//! (`tower::ServiceExt::oneshot`) with a fake Gotenberg for PDF.

// Each test binary uses a different part of these.
#![allow(dead_code)]

use std::io::{Cursor, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use base64::Engine as _;
use bloomcast_convert::{Gotenberg, Router};
use bloomcast_server::Config;
use serde_json::Value;
use tower::ServiceExt;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

pub const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const DOCX_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

pub fn docx(body: &str) -> Vec<u8> {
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

pub fn hello() -> String {
    b64(&docx("<w:p><w:r><w:t>Xin chào {{name}}</w:t></w:r></w:p>"))
}

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn config() -> Config {
    Config {
        max_body_bytes: 1024 * 1024,
        timeout: Duration::from_secs(5),
        api_key: None,
        template_dir: None,
        ..Config::default()
    }
}

pub fn app(converters: Router, config: Config) -> axum::Router {
    bloomcast_server::app(converters, config).unwrap()
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.body)))
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }
}

pub async fn call(router: axum::Router, request: Request<Body>) -> Reply {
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

pub fn post_json(path: &str, body: &Value) -> Request<Body> {
    Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

pub async fn render(body: Value) -> Reply {
    call(
        app(Router::default(), config()),
        post_json("/v1/render", &body),
    )
    .await
}

/// A fake Gotenberg answering `answer` (status, body) after `delay`; returns its URL
/// and the file names it received.
pub async fn fake_gotenberg(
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

pub async fn pdf_app(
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

// ---------- stored templates ----------

/// A fresh, empty folder under the system temp folder.
pub fn store_dir(name: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("bloomcast-store-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

pub fn stored_app(dir: &std::path::Path) -> axum::Router {
    app(
        Router::default(),
        Config {
            template_dir: Some(dir.to_path_buf()),
            // The tests send no API key.
            allow_anonymous: true,
            ..config()
        },
    )
}

pub fn greeting(word: &str) -> Vec<u8> {
    docx(&format!(
        "<w:p><w:r><w:t>{word} {{{{name}}}}</w:t></w:r></w:p>"
    ))
}

pub fn document_xml(docx: Vec<u8>) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    xml
}

pub fn send(method: &str, path: &str, body: Option<&Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(path);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap()
}
