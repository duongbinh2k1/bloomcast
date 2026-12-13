//! LibreOffice through Gotenberg (MIT): `POST /forms/libreoffice/convert`.
//!
//! PDF/A is asked for with a form field whose name changed in Gotenberg 9
//! (`pdfa` became `nativePdfa`). Gotenberg 8 ignores the new name without an
//! error and returns a plain PDF, so the version is read once from
//! `GET /version` before the first PDF/A conversion.

use std::sync::{Arc, OnceLock};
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
    version_url: String,
    /// The PDF/A field this instance understands, once known.
    pdfa_field: Arc<OnceLock<&'static str>>,
}

impl Gotenberg {
    /// `timeout` bounds each conversion, connection included.
    pub fn new(base_url: &str, timeout: Duration) -> Result<Self, ConvertError> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| backend_error(&e))?;
        let base = base_url.trim_end_matches('/');
        Ok(Self {
            client,
            endpoint: format!("{base}/forms/libreoffice/convert"),
            version_url: format!("{base}/version"),
            pdfa_field: Arc::default(),
        })
    }

    /// `nativePdfa` from Gotenberg 9 on, `pdfa` before (or when the instance
    /// has no `/version`). Not remembered when Gotenberg cannot be reached.
    async fn pdfa_field(&self) -> Result<&'static str, ConvertError> {
        if let Some(field) = self.pdfa_field.get() {
            return Ok(field);
        }
        let response = self
            .client
            .get(&self.version_url)
            .send()
            .await
            .map_err(|e| failure(&e))?;
        let version = if response.status().is_success() {
            response.text().await.map_err(|e| failure(&e))?
        } else {
            String::new()
        };
        let field = pdfa_field_for(&version);
        Ok(self.pdfa_field.get_or_init(|| field))
    }

    async fn run(&self, input: Vec<u8>, request: ConvertRequest) -> Result<Vec<u8>, ConvertError> {
        let file = Part::bytes(input).file_name(format!("document.{}", request.input.extension()));
        let mut form = Form::new().part("files", file);
        if request.output == OutputFormat::PdfA2b {
            form = form.text(self.pdfa_field().await?, "PDF/A-2b");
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

/// The PDF/A field for a `GET /version` answer such as `9.13.1`.
fn pdfa_field_for(version: &str) -> &'static str {
    let major = version
        .trim()
        .trim_matches('"')
        .trim_start_matches('v')
        .split('.')
        .next()
        .and_then(|m| m.parse::<u32>().ok());
    match major {
        Some(m) if m >= 9 => "nativePdfa",
        _ => "pdfa",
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

#[cfg(test)]
mod tests {
    use super::pdfa_field_for;

    #[test]
    fn pdfa_field_follows_the_major_version() {
        assert_eq!(pdfa_field_for("9.13.1"), "nativePdfa");
        assert_eq!(pdfa_field_for("10.0.0\n"), "nativePdfa");
        assert_eq!(pdfa_field_for("\"v9.0.0\""), "nativePdfa");
        assert_eq!(pdfa_field_for("8.40.0"), "pdfa");
        assert_eq!(pdfa_field_for(""), "pdfa");
        assert_eq!(pdfa_field_for("not a version"), "pdfa");
    }
}
