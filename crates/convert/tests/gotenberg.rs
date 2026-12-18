//! The Gotenberg backend against a fake Gotenberg.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use bloomcast_convert::{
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
    fake_version(mode, None).await
}

/// `version`: what `GET /version` answers; `None` for an instance without it.
async fn fake_version(mode: Mode, version: Option<&'static str>) -> (String, Seen) {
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
    let mut app = axum::Router::new()
        .route("/forms/libreoffice/convert", post(handler))
        .with_state((mode, Arc::clone(&seen)));
    if let Some(version) = version {
        app = app.route("/version", get(move || async move { version }));
    }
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

/// The PDF/A field sent to an instance answering `version` (twice, so the
/// second conversion uses the remembered field).
async fn pdf_a_field(version: Option<&'static str>) -> Vec<String> {
    let (url, seen) = fake_version(Mode::Pdf, version).await;
    let gotenberg = Gotenberg::new(&url, Duration::from_secs(5)).unwrap();
    let request = ConvertRequest {
        output: OutputFormat::PdfA2b,
        ..DOCX
    };
    for _ in 0..2 {
        gotenberg.convert(b"PK".to_vec(), request).await.unwrap();
    }
    let seen = seen.lock().unwrap();
    seen.iter()
        .filter(|(_, file, value)| file.is_none() && value == b"PDF/A-2b")
        .map(|(name, _, _)| name.clone())
        .collect()
}

#[tokio::test]
async fn pdf_a_uses_the_field_gotenberg_8_knows() {
    assert_eq!(pdf_a_field(Some("8.40.0")).await, ["pdfa", "pdfa"]);
}

#[tokio::test]
async fn pdf_a_uses_the_field_gotenberg_9_renamed() {
    assert_eq!(
        pdf_a_field(Some("9.13.1")).await,
        ["nativePdfa", "nativePdfa"]
    );
}

#[tokio::test]
async fn pdf_a_falls_back_to_the_old_field_without_a_version_route() {
    assert_eq!(pdf_a_field(None).await, ["pdfa", "pdfa"]);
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

/// A backend that answers with a fixed result.
struct Fake {
    name: &'static str,
    answer: Result<&'static [u8], ConvertError>,
    calls: std::sync::atomic::AtomicUsize,
}

impl Fake {
    fn new(name: &'static str, answer: Result<&'static [u8], ConvertError>) -> Arc<Self> {
        Arc::new(Self {
            name,
            answer,
            calls: Default::default(),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl bloomcast_convert::Converter for Fake {
    fn name(&self) -> &'static str {
        self.name
    }

    fn convert(
        &self,
        _input: Vec<u8>,
        _request: ConvertRequest,
    ) -> bloomcast_convert::ConvertFuture<'_> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let answer = self.answer.clone().map(<[u8]>::to_vec);
        Box::pin(async move { answer })
    }
}

fn pdf_request() -> ConvertRequest {
    ConvertRequest {
        input: bloomcast_convert::InputFormat::Docx,
        output: bloomcast_convert::OutputFormat::Pdf,
    }
}

#[tokio::test]
async fn auto_falls_back_in_order_and_names_engines_explicitly() {
    let unsupported = ConvertError::Unsupported {
        backend: "fast",
        message: "uses images".to_string(),
        features: vec!["images"],
    };
    let fast = Fake::new("fast", Err(unsupported.clone()));
    let slow = Fake::new("slow", Ok(b"%PDF-slow"));
    let router = Router::default()
        .with(slow.clone())
        .with(fast.clone())
        .auto_order(["fast", "missing", "slow"]);
    assert_eq!(
        router
            .auto_backends()
            .iter()
            .map(|b| b.name())
            .collect::<Vec<_>>(),
        ["fast", "slow"]
    );

    let converted = router
        .convert("auto", b"docx".to_vec(), pdf_request())
        .await
        .unwrap();
    assert_eq!(converted.backend, "slow");
    assert_eq!(converted.pdf, b"%PDF-slow");
    assert!(converted.fallback.unwrap().contains("uses images"));
    assert_eq!(
        converted.skipped,
        [bloomcast_convert::Skipped {
            backend: "fast",
            features: vec!["images"],
        }]
    );

    // Named: no fallback, the backend's own error.
    let err = router
        .convert("fast", b"docx".to_vec(), pdf_request())
        .await
        .unwrap_err();
    assert_eq!(err, unsupported);
    assert_eq!((fast.calls(), slow.calls()), (2, 1));

    // Every backend failing: the last error.
    let failing = Router::default()
        .with(Fake::new("a", Err(unsupported)))
        .with(Fake::new("b", Err(ConvertError::Timeout { backend: "b" })));
    let err = failing
        .convert("auto", b"docx".to_vec(), pdf_request())
        .await
        .unwrap_err();
    assert_eq!(err, ConvertError::Timeout { backend: "b" });
}

#[tokio::test]
async fn auto_order_left_empty_keeps_registration_order() {
    let router = Router::default()
        .with(Fake::new("first", Ok(b"%PDF-1")))
        .with(Fake::new("second", Ok(b"%PDF-2")));
    let converted = router
        .convert("auto", Vec::new(), pdf_request())
        .await
        .unwrap();
    assert_eq!(converted.backend, "first");
    assert_eq!(converted.fallback, None);
    assert!(converted.skipped.is_empty());
}

/// A backend that cannot lay out one feature.
struct Picky(&'static str);

impl bloomcast_convert::Converter for Picky {
    fn name(&self) -> &'static str {
        self.0
    }

    fn convert(
        &self,
        _input: Vec<u8>,
        _request: ConvertRequest,
    ) -> bloomcast_convert::ConvertFuture<'_> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn gaps(&self, _docx: &[u8]) -> Vec<bloomcast_convert::Gap> {
        vec![bloomcast_convert::Gap {
            backend: self.0,
            feature: "shapes",
            description: "a shape",
            detail: None,
            next: None,
        }]
    }
}

#[test]
fn gaps_name_the_backend_auto_goes_on_to() {
    let router = Router::default()
        .with(Arc::new(Picky("typst")))
        .with(Fake::new("libreoffice", Ok(b"%PDF")))
        .auto_order(["typst", "libreoffice"]);
    let gaps = router.gaps(b"docx");
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].next, Some("libreoffice"));
    // Alone, the PDF has nowhere else to go.
    let alone = Router::default().with(Arc::new(Picky("typst")));
    assert_eq!(alone.gaps(b"docx")[0].next, None);
    assert!(Router::default().gaps(b"docx").is_empty());
}
