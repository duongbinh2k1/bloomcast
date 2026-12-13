//! Reading a render/lint request from JSON or multipart.

use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Request};
use axum::http::header;
use base64::Engine as _;
use bloomcast_convert::OutputFormat;
use serde::Deserialize;
use serde_json::Value;

use crate::ApiError;

#[derive(Debug, Clone, Copy, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Output {
    #[default]
    Docx,
    Pdf,
    Pdfa,
}

impl Output {
    /// The converter's target, or `None` for DOCX.
    pub(crate) fn pdf(self) -> Option<OutputFormat> {
        match self {
            Self::Docx => None,
            Self::Pdf => Some(OutputFormat::Pdf),
            Self::Pdfa => Some(OutputFormat::PdfA2b),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenderOptions {
    #[serde(default)]
    pub strict: bool,
    pub locale: Option<String>,
    pub strip_comments: Option<bool>,
    /// `auto` or a converter name.
    #[serde(default = "auto")]
    pub engine: String,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            strict: false,
            locale: None,
            strip_comments: None,
            engine: auto(),
        }
    }
}

fn auto() -> String {
    "auto".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TemplateRef {
    inline: Option<String>,
    id: Option<String>,
    version: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonBody {
    template: Option<TemplateRef>,
    #[serde(default)]
    data: Value,
    #[serde(default)]
    output: Output,
    #[serde(default)]
    options: RenderOptions,
}

impl TemplateRef {
    /// Where a JSON request's `template` points.
    pub(crate) fn source(template: Option<Self>) -> Result<Source, ApiError> {
        let template = template.ok_or_else(|| ApiError::bad_request("missing \"template\""))?;
        Ok(match (template.inline, template.id, template.version) {
            (Some(inline), None, None) => {
                Source::Inline(decode_base64("template.inline", &inline)?)
            }
            (None, Some(id), version) => Source::Stored { id, version },
            (None, None, Some(_)) => {
                return Err(ApiError::bad_request("template.version needs template.id"));
            }
            (Some(_), _, _) => {
                return Err(ApiError::bad_request(
                    "send either template.inline or template.id, not both",
                ));
            }
            (None, None, None) => {
                return Err(ApiError::bad_request(
                    "missing \"template.inline\" (base64 .docx) or \"template.id\"",
                ));
            }
        })
    }
}

/// Where the template comes from.
#[derive(Debug)]
pub(crate) enum Source {
    Inline(Vec<u8>),
    /// A stored template; the latest version when `version` is `None`.
    Stored {
        id: String,
        version: Option<u64>,
    },
}

/// A request, whichever way it came.
#[derive(Debug)]
pub(crate) struct Job {
    pub template: Source,
    pub data: Value,
    pub output: Output,
    pub options: RenderOptions,
}

impl Job {
    pub(crate) async fn read(request: Request) -> Result<Self, ApiError> {
        let content_type = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if content_type.starts_with("application/json") {
            let body = Bytes::from_request(request, &())
                .await
                .map_err(|e| ApiError::body(e.status(), e.body_text()))?;
            Self::from_json(&body)
        } else if content_type.starts_with("multipart/form-data") {
            let form = Multipart::from_request(request, &())
                .await
                .map_err(|e| ApiError::body(e.status(), e.body_text()))?;
            Self::from_multipart(form).await
        } else {
            Err(ApiError::unsupported_media_type())
        }
    }

    fn from_json(body: &[u8]) -> Result<Self, ApiError> {
        let body: JsonBody = serde_json::from_slice(body)
            .map_err(|e| ApiError::bad_request(format!("invalid request: {e}")))?;
        let template = TemplateRef::source(body.template)?;
        Ok(Self {
            template,
            data: body.data,
            output: body.output,
            options: body.options,
        })
    }

    async fn from_multipart(mut form: Multipart) -> Result<Self, ApiError> {
        let mut template = None;
        let mut template_id = None;
        let mut template_version = None;
        let mut data = Value::Null;
        let mut output = Output::default();
        let mut options = RenderOptions::default();
        while let Some(field) = form
            .next_field()
            .await
            .map_err(|e| ApiError::body(e.status(), e.body_text()))?
        {
            let name = field.name().unwrap_or_default().to_string();
            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError::body(e.status(), e.body_text()))?;
            let parse = |what: &str| {
                let what = what.to_string();
                move |e: serde_json::Error| {
                    ApiError::bad_request(format!("invalid \"{what}\" field: {e}"))
                }
            };
            match name.as_str() {
                "template" => template = Some(bytes.to_vec()),
                "template_id" => template_id = Some(text(&bytes)),
                "template_version" => {
                    let text = text(&bytes);
                    let n = text.parse().map_err(|_| {
                        ApiError::bad_request(format!(
                            "invalid \"template_version\" field: \"{text}\" is not a version number"
                        ))
                    })?;
                    template_version = Some(n);
                }
                "data" => data = serde_json::from_slice(&bytes).map_err(parse("data"))?,
                "options" => options = serde_json::from_slice(&bytes).map_err(parse("options"))?,
                "output" => {
                    let text = format!("\"{}\"", String::from_utf8_lossy(&bytes).trim());
                    output = serde_json::from_str(&text).map_err(parse("output"))?;
                }
                other => return Err(ApiError::bad_request(format!("unknown field \"{other}\""))),
            }
        }
        let template = match (template, template_id, template_version) {
            (Some(bytes), None, None) => Source::Inline(bytes),
            (None, Some(id), version) => Source::Stored { id, version },
            (Some(_), Some(_), _) => {
                return Err(ApiError::bad_request(
                    "send either a \"template\" file or \"template_id\", not both",
                ));
            }
            (_, None, Some(_)) => {
                return Err(ApiError::bad_request(
                    "\"template_version\" needs \"template_id\"",
                ));
            }
            (None, None, None) => {
                return Err(ApiError::bad_request(
                    "missing \"template\" file field or \"template_id\"",
                ));
            }
        };
        Ok(Self {
            template,
            data,
            output,
            options,
        })
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

/// Base64 with any whitespace (line breaks) ignored.
pub(crate) fn decode_base64(what: &str, text: &str) -> Result<Vec<u8>, ApiError> {
    let compact: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact)
        .map_err(|e| ApiError::bad_request(format!("{what} is not valid base64: {e}")))
}
