//! bloomcast-server: The OpenAPI document matches the routes.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;

use common::{call, send, store_dir, stored_app};

/// Every route the app serves, as `METHOD /path` (axum cannot list them).
const ROUTES: &[&str] = &[
    "get /healthz",
    "get /openapi.json",
    "post /v1/render",
    "post /v1/lint",
    "post /v1/schema",
    "get /v1/stats",
    "get /v1/templates",
    "post /v1/templates",
    "get /v1/templates/{id}",
    "put /v1/templates/{id}",
    "delete /v1/templates/{id}",
    "get /v1/templates/{id}/schema",
    "get /v1/templates/{id}/file",
    "post /v1/jobs",
    "get /v1/jobs/{id}",
    "delete /v1/jobs/{id}",
    "get /v1/jobs/{id}/items/{index}",
    "get /v1/jobs/{id}/result",
];

#[tokio::test]
async fn openapi_describes_every_route_and_is_served() {
    let spec: Value = serde_json::from_str(bloomcast_server::OPENAPI).unwrap();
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
    let text = bloomcast_server::OPENAPI;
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
