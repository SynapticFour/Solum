// SPDX-License-Identifier: Apache-2.0

//! The OpenAPI document must describe this router, and nothing else.
//!
//! A hand-written API document is worth having only if something stops it drifting. The
//! drift is always one-sided and quiet: a route is added, the document is not touched,
//! and nothing is wrong with the document -- it simply stops mentioning everything.
//! Nobody reading it can tell, because the gap is invisible from inside.
//!
//! So both directions are checked here, and methods as well as paths:
//!
//!   * every path in the document answers on the router (a 405 to an odd method means
//!     the route exists; a 404 means it does not);
//!   * every method the router accepts on that path is described, read back out of the
//!     `Allow` header the router sets when it refuses one;
//!   * every `.route()` in the sidecar's source appears in the document.
//!
//! The last one reads the source, which is usually a poor way to learn what a program
//! does. It is acceptable here because the routes are all in one file in one uniform
//! form, and because the test refuses to pass if it finds fewer than it expects -- a
//! parse that stops matching fails loudly instead of quietly approving everything.

use std::collections::BTreeSet;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use serde_json::Value;
use solum_sidecar::{app_router, build_state, SidecarConfig};
use tempfile::tempdir;
use tower::ServiceExt;

const DOCUMENT: &str = include_str!("../openapi.json");
const SOURCE: &str = include_str!("../src/lib.rs");
/// Fewer than this and the source scan has stopped working, not the router shrunk.
const ROUTES_AT_LEAST: usize = 18;

/// `:name` and `{name}` are the same template; compare them in one form.
fn canonical(path: &str) -> String {
    path.split('/')
        .map(|segment| match segment.strip_prefix(':') {
            Some(name) => format!("{{{name}}}"),
            None => segment.to_string(),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// A concrete URI for a template, so the router can be asked about it.
fn concrete(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if segment.starts_with('{') && segment.ends_with('}') {
                "probe"
            } else {
                segment
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn routes_in_source() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (index, _) in SOURCE.match_indices(".route(") {
        let rest = &SOURCE[index + ".route(".len()..];
        let Some(open) = rest.find('"') else { continue };
        // Only a string literal may sit between the paren and the path; anything else
        // means this is not a plain .route("path", ...) call.
        if rest[..open].chars().any(|c| !c.is_whitespace()) {
            continue;
        }
        let Some(close) = rest[open + 1..].find('"') else {
            continue;
        };
        let path = &rest[open + 1..open + 1 + close];
        if path.starts_with('/') {
            found.insert(canonical(path));
        }
    }
    found
}

/// A sidecar with nothing behind it. Only the shape of the router matters here, so the
/// state is the cheapest one that builds: ephemeral keys, temp files, no CDR, no FHIR.
async fn ephemeral_state() -> std::sync::Arc<solum_sidecar::AppState> {
    std::env::set_var("SOLUM_ALLOW_EPHEMERAL", "1");
    let dir = tempdir().expect("tempdir");
    let config = SidecarConfig {
        bind: "127.0.0.1:0".parse().expect("bind"),
        profile: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../config/profiles/dev-local.toml"),
        audit: dir.path().join("audit.jsonl"),
        consent_store: dir.path().join("consent.jsonl"),
        token: "probe-token".to_string(),
        keys_dir: None,
        ephemeral: true,
        wrapped_keys_dir: None,
        org_iam_config: None,
        jwks_url: None,
        jwks_file: None,
        oidc_issuer: None,
        oidc_audience: None,
        ehrbase_url: None,
        cdr_template_opt: None,
        fhir_store: None,
        subject_link_store: None,
        dual_write_dead_letter: None,
        allow_internal_bind: false,
    };
    // The tempdir must outlive the state, so leak it: this process is one test.
    std::mem::forget(dir);
    build_state(&config).await.expect("build_state")
}

#[tokio::test]
async fn the_document_describes_this_router_and_nothing_else() {
    let document: Value = serde_json::from_str(DOCUMENT).expect("openapi.json must parse");
    let app = app_router(ephemeral_state().await);

    let paths = document
        .get("paths")
        .and_then(Value::as_object)
        .expect("the document must have paths");
    let documented: BTreeSet<String> = paths.keys().map(|path| canonical(path)).collect();

    let registered = routes_in_source();
    assert!(
        registered.len() >= ROUTES_AT_LEAST,
        "the source scan found only {} routes; it has stopped matching, so this test \
         would approve anything",
        registered.len()
    );

    let undocumented: Vec<&String> = registered.difference(&documented).collect();
    assert!(
        undocumented.is_empty(),
        "{} route(s) the router serves are not in openapi.json: {:?}",
        undocumented.len(),
        undocumented
    );
    let invented: Vec<&String> = documented.difference(&registered).collect();
    assert!(
        invented.is_empty(),
        "{} path(s) in openapi.json that the router does not serve: {:?}",
        invented.len(),
        invented
    );

    // And the verbs. The router names what it accepts when it refuses one.
    for (path, entry) in paths {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::from_bytes(b"PROPFIND").expect("valid method token"))
                    .uri(concrete(path))
                    // The token middleware runs before routing, so without it every
                    // probe is a 401 and the router never gets to say which methods
                    // it would have accepted.
                    .header(solum_sidecar::SIDECAR_TOKEN_HEADER, "probe-token")
                    .body(Body::empty())
                    .expect("probe request"),
            )
            .await
            .expect("router error is infallible");
        assert_ne!(
            response.status(),
            StatusCode::NOT_FOUND,
            "{path} is documented but the router returns 404 for it"
        );
        assert_eq!(
            response.status(),
            StatusCode::METHOD_NOT_ALLOWED,
            "{path} probe returned {}, expected 405",
            response.status()
        );
        let answered: BTreeSet<String> = response
            .headers()
            .get(axum::http::header::ALLOW)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .split(',')
            .map(|method| method.trim().to_ascii_lowercase())
            .filter(|method| !method.is_empty() && method != "head" && method != "options")
            .collect();
        let described: BTreeSet<String> = entry
            .as_object()
            .expect("each path entry is an object")
            .keys()
            .map(|key| key.to_ascii_lowercase())
            .filter(|key| matches!(key.as_str(), "get" | "put" | "post" | "delete" | "patch"))
            .collect();
        let missing: Vec<&String> = answered.difference(&described).collect();
        assert!(
            missing.is_empty(),
            "{path} answers {answered:?} but the document does not describe {missing:?}"
        );
        let imagined: Vec<&String> = described.difference(&answered).collect();
        assert!(
            imagined.is_empty(),
            "{path} is documented for {imagined:?}, which the router does not answer"
        );
    }
}
