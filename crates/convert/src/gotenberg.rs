//! LibreOffice through Gotenberg (MIT): `POST /forms/libreoffice/convert`.

use std::time::Duration;

use reqwest::multipart::{Form, Part};

use crate::{ConvertError, ConvertFuture, ConvertRequest, Converter, OutputFormat};

const NAME: &str = "libreoffice";
/// Longest error body quoted back.
const MAX_ERROR_CHARS: usize = 300;

/// A Gotenberg instance, e.g. `http://gotenberg:3000`.
#[derive(Debug, Clone)]
pub struct Gotenberg {
    client: reqwest::Client,
    endpoint: String,
}

impl Gotenberg {
    /// `timeout` bounds each conversion, connection included.
    pub fn new(base_url: &str, timeout: Duration) -> Result<Self, ConvertError> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| backend_error(&e))?;
        Ok(Self {
            client,
            endpoint: format!(
                "{}/forms/libreoffice/convert",
                base_url.trim_end_matches('/')
            ),
        })
    }

    async fn run(&self, input: Vec<u8>, request: ConvertRequest) -> Result<Vec<u8>, ConvertError> {
        let file = Part::bytes(input).file_name(format!("document.{}", request.input.extension()));
        let mut form = Form::new().part("files", file);
        if request.output == OutputFormat::PdfA2b {
            form = form.text("pdfa", "PDF/A-2b");
        }
        let response = self
            .client
            .post(&self.endpoint)
            .multipart(form)
            .send()
            .await
            .map_err(|e| failure(&e))?;
        let status = response.status();
        let body = response.bytes().await.map_err(|e| failure(&e))?;
        if !status.is_success() {
            let text: String = String::from_utf8_lossy(&body)
                .chars()
                .take(MAX_ERROR_CHARS)
                .collect();
            return Err(ConvertError::Backend {
                backend: NAME,
                message: format!("HTTP {status}: {}", text.trim()),
            });
        }
        if !body.starts_with(b"%PDF") {
            return Err(ConvertError::Backend {
                backend: NAME,
                message: "the answer is not a PDF".to_string(),
            });
        }
        Ok(body.to_vec())
    }
}

impl Converter for Gotenberg {
    fn name(&self) -> &'static str {
        NAME
    }

    fn convert(&self, input: Vec<u8>, request: ConvertRequest) -> ConvertFuture<'_> {
        Box::pin(self.run(input, request))
    }
}

fn failure(error: &reqwest::Error) -> ConvertError {
    if error.is_timeout() {
        ConvertError::Timeout { backend: NAME }
    } else {
        backend_error(error)
    }
}

fn backend_error(error: &reqwest::Error) -> ConvertError {
    ConvertError::Backend {
        backend: NAME,
        message: error.to_string(),
    }
}
