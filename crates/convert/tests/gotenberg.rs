//! The Gotenberg backend against a fake Gotenberg.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::routing::post;
use docgen_convert::{
    ConvertError, ConvertRequest, Converter, Gotenberg, InputFormat, OutputFormat, Router,
};

#[derive(Clone, Copy)]
enum Mode {
    Pdf,
    Fail,
    NotPdf,
    Slow,
}

/// Fields received: (name, file name, value bytes).
type Seen = Arc<Mutex<Vec<(String, Option<String>, Vec<u8>)>>>;

async fn fake(mode: Mode) -> (String, Seen) {
    let seen: Seen = Arc::default();
    let handler = |State((mode, seen)): State<(Mode, Seen)>, mut form: Multipart| async move {
        while let Some(field) = form.next_field().await.unwrap() {
            let name = field.name().unwrap_or_default().to_string();
            let file = field.file_name().map(str::to_string);
            let bytes = field.bytes().await.unwrap().to_vec();
            seen.lock().unwrap().push((name, file, bytes));
        }
        match mode {
            Mode::Pdf => (StatusCode::OK, b"%PDF-1.7 fake".to_vec()),
            Mode::Fail => (
                StatusCode::INTERNAL_SERVER_ERROR,
                b"LibreOffice crashed".to_vec(),
            ),
            Mode::NotPdf => (StatusCode::OK, b"<html>".to_vec()),
            Mode::Slow => {
                tokio::time::sleep(Duration::from_secs(5)).await;
                (StatusCode::OK, b"%PDF late".to_vec())
            }
        }
    };
    let app = axum::Router::new()
        .route("/forms/libreoffice/convert", post(handler))
        .with_state((mode, Arc::clone(&seen)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, seen)
}

const DOCX: ConvertRequest = ConvertRequest {
    input: InputFormat::Docx,
    output: OutputFormat::Pdf,
};

#[tokio::test]
async fn converts_and_sends_the_docx_as_a_file() {
    let (url, seen) = fake(Mode::Pdf).await;
    let gotenberg = Gotenberg::new(&format!("{url}/"), Duration::from_secs(5)).unwrap();
    let pdf = gotenberg
        .convert(b"PK fake docx".to_vec(), DOCX)
        .await
        .unwrap();
    assert_eq!(pdf, b"%PDF-1.7 fake");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "files");
    assert_eq!(seen[0].1.as_deref(), Some("document.docx"));
    assert_eq!(seen[0].2, b"PK fake docx");
}

#[tokio::test]
async fn pdf_a_is_requested_with_a_form_field() {
    let (url, seen) = fake(Mode::Pdf).await;
    let gotenberg = Gotenberg::new(&url, Duration::from_secs(5)).unwrap();
    let request = ConvertRequest {
        output: OutputFormat::PdfA2b,
        ..DOCX
    };
    gotenberg.convert(b"PK".to_vec(), request).await.unwrap();
    let seen = seen.lock().unwrap();
    assert!(
        seen.iter()
            .any(|(name, _, value)| name == "pdfa" && value == b"PDF/A-2b"),
        "{seen:?}"
    );
}

#[tokio::test]
async fn failures_timeouts_and_non_pdf_answers_are_errors() {
    let (url, _) = fake(Mode::Fail).await;
    let err = Gotenberg::new(&url, Duration::from_secs(5))
        .unwrap()
        .convert(b"PK".to_vec(), DOCX)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ConvertError::Backend { message, .. } if message.contains("500") && message.contains("LibreOffice crashed")),
        "{err}"
    );

    let (url, _) = fake(Mode::NotPdf).await;
    let err = Gotenberg::new(&url, Duration::from_secs(5))
        .unwrap()
        .convert(b"PK".to_vec(), DOCX)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("not a PDF"), "{err}");

    let (url, _) = fake(Mode::Slow).await;
    let err = Gotenberg::new(&url, Duration::from_millis(300))
        .unwrap()
        .convert(b"PK".to_vec(), DOCX)
        .await
        .unwrap_err();
    assert_eq!(
        err,
        ConvertError::Timeout {
            backend: "libreoffice"
        }
    );

    let err = Gotenberg::new("http://127.0.0.1:9", Duration::from_secs(2))
        .unwrap()
        .convert(b"PK".to_vec(), DOCX)
        .await
        .unwrap_err();
    assert!(matches!(err, ConvertError::Backend { .. }), "{err}");
}

#[tokio::test]
async fn router_picks_by_name_or_first() {
    let empty = Router::default();
    assert!(
        empty
            .pick("auto")
            .unwrap_err()
            .to_string()
            .contains("not configured")
    );
    let router = Router::default().with(Arc::new(
        Gotenberg::new("http://x", Duration::from_secs(1)).unwrap(),
    ));
    assert_eq!(router.pick("auto").unwrap().name(), "libreoffice");
    assert_eq!(router.pick("libreoffice").unwrap().name(), "libreoffice");
    let err = router.pick("typst").unwrap_err().to_string();
    assert!(
        err.contains("typst") && err.contains("libreoffice"),
        "{err}"
    );
}
