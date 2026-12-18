//! bloomcast-server: Lint, schema, API key and the PDF engines (Typst, auto).

mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bloomcast_convert::{Gotenberg, Router};
use bloomcast_server::Config;
use serde_json::json;

use common::{app, b64, call, config, docx, fake_gotenberg, hello, post_json};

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
    let fonts = bloomcast_typst::FontSet::from_data(typst_assets::fonts().map(|f| f.to_vec()));
    let converters = Router::default().with(Arc::new(bloomcast_typst::TypstConverter::new(fonts)));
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
    assert_eq!(reply.header("x-bloomcast-engine"), "typst");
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
    let fonts = bloomcast_typst::FontSet::from_data(typst_assets::fonts().map(|f| f.to_vec()));
    let converters = Router::default()
        .with(Arc::new(
            Gotenberg::new(&url, Duration::from_secs(10)).unwrap(),
        ))
        .with(Arc::new(bloomcast_typst::TypstConverter::new(fonts)))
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
    assert_eq!(reply.header("x-bloomcast-engine"), "typst");
    assert_eq!(reply.header("x-bloomcast-fallback"), "");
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
    let reply = call(router.clone(), post_json("/v1/render", &request)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-bloomcast-engine"), "libreoffice");
    assert!(reply.header("x-bloomcast-fallback").contains("equations"));
    assert_eq!(reply.body, b"%PDF-fake");
    assert_eq!(seen.lock().unwrap().len(), 1);

    // Both counted, the fallback under the feature that caused it.
    let stats = call(
        router,
        axum::http::Request::get("/v1/stats")
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await
    .json();
    assert_eq!(
        stats["pdf"],
        json!({"libreoffice": 1, "typst": 1}),
        "{stats}"
    );
    assert_eq!(stats["pdf_failed"], 0);
    assert_eq!(
        stats["fallbacks"],
        json!({"typst": {"total": 1, "features": {"equations": 1}, "errors": 0}})
    );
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

impl bloomcast_convert::Converter for NoShapes {
    fn name(&self) -> &'static str {
        "typst"
    }

    fn convert(
        &self,
        _input: Vec<u8>,
        _request: bloomcast_convert::ConvertRequest,
    ) -> bloomcast_convert::ConvertFuture<'_> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn gaps(&self, _docx: &[u8]) -> Vec<bloomcast_convert::Gap> {
        vec![bloomcast_convert::Gap {
            backend: "typst",
            feature: "shapes",
            description: "a shape",
            detail: None,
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

/// The spreadsheet fixture's template, its formula `E6+E7` replaced.
fn spreadsheet(formula: &str) -> String {
    let path = format!(
        "{}/../../fixtures/spreadsheet-report/template.xlsx",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut package =
        bloomcast_ooxml::Package::read(&std::fs::read(path).unwrap(), &Default::default()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let xml = String::from_utf8(package.part(sheet).unwrap().to_vec()).unwrap();
    let xml = xml.replace("<f>E6+E7</f>", &format!("<f>{formula}</f>"));
    package.set_part(sheet, xml.into_bytes()).unwrap();
    b64(&package.write().unwrap())
}

#[tokio::test]
async fn auto_engine_prints_spreadsheets_with_typst() {
    let (url, seen) = fake_gotenberg((200, b"%PDF-fake"), Duration::ZERO).await;
    let fonts = bloomcast_typst::FontSet::from_data(typst_assets::fonts().map(|f| f.to_vec()));
    let converters = Router::default()
        .with(Arc::new(
            Gotenberg::new(&url, Duration::from_secs(10)).unwrap(),
        ))
        .with(Arc::new(bloomcast_typst::TypstConverter::new(fonts)))
        .auto_order(["typst", "libreoffice"]);
    let router = app(converters, config());
    let data: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{}/../../fixtures/spreadsheet-report/data.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    )
    .unwrap();

    let request = json!({
        "template": {"inline": spreadsheet("E6+E7")},
        "data": data,
        "output": "pdf",
    });
    let reply = call(router.clone(), post_json("/v1/render", &request)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-bloomcast-engine"), "typst");
    assert!(reply.body.starts_with(b"%PDF-"));
    assert!(seen.lock().unwrap().is_empty());

    // A function the backend cannot compute: LibreOffice prints it.
    let unknown = spreadsheet("NOSUCHFN(E6)");
    let request = json!({
        "template": {"inline": unknown},
        "data": data,
        "output": "pdf",
    });
    let reply = call(router.clone(), post_json("/v1/render", &request)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-bloomcast-engine"), "libreoffice");
    assert!(reply.header("x-bloomcast-fallback").contains("formulas"));

    // The lint names the gap, at the workbook.
    let report = call(
        router,
        post_json("/v1/lint", &json!({"template": {"inline": unknown}})),
    )
    .await
    .json();
    let w201 = &report["warnings"][0];
    assert_eq!(w201["code"], "W201", "{report}");
    assert_eq!(w201["location"]["part"], "xl/workbook.xml");
}

#[tokio::test]
async fn auto_engine_prints_presentations_with_typst() {
    let (url, seen) = fake_gotenberg((200, b"%PDF-fake"), Duration::ZERO).await;
    let fonts = bloomcast_typst::FontSet::from_data(typst_assets::fonts().map(|f| f.to_vec()));
    let converters = Router::default()
        .with(Arc::new(
            Gotenberg::new(&url, Duration::from_secs(10)).unwrap(),
        ))
        .with(Arc::new(bloomcast_typst::TypstConverter::new(fonts)))
        .auto_order(["typst", "libreoffice"]);
    let router = app(converters, config());
    let read = |name: &str| {
        std::fs::read(format!(
            "{}/../../fixtures/presentation-slides/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    };
    let data: serde_json::Value = serde_json::from_slice(&read("data.json")).unwrap();
    let request = json!({
        "template": {"inline": b64(&read("template.pptx"))},
        "data": data,
        "output": "pdf",
    });
    let reply = call(router, post_json("/v1/render", &request)).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(reply.header("x-bloomcast-engine"), "typst");
    assert!(reply.body.starts_with(b"%PDF-"));
    assert!(seen.lock().unwrap().is_empty());
}
