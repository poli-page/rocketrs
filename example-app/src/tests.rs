//! The demo routes against a local fake of the Poli Page API.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use poli_page_rocket::PoliPageFairing;
use rocket::http::{ContentType, Status};
use rocket::local::asynchronous::{Client, LocalResponse};
use serde_json::{json, Value};

mod fake_error;

/// A request the fake API received.
struct Seen {
    method: String,
    path: String,
    body: Value,
}

/// Starts a fake API on a free local port that records what it receives. It
/// serves `GET /v1/documents/doc_1/preview`,
/// `POST /v1/documents/doc_1/thumbnails`, `POST /v1/render` when the template
/// is `invoice` (with `GET /storage/invoice.pdf` as its presigned URL),
/// `GET /v1/documents/doc_nohash` (a descriptor without `sha256`), and
/// answers everything else with the API's `404 TEMPLATE_NOT_FOUND` body.
fn fake_api() -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let origin = base_url.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let mut parts = request_line.split_whitespace();
            let method = parts.next().unwrap_or_default().to_owned();
            let path = parts.next().unwrap_or_default().to_owned();
            let mut content_length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; content_length];
            reader.read_exact(&mut body).unwrap();
            let renders_invoice = path == "/v1/render"
                && serde_json::from_slice::<Value>(&body).is_ok_and(|b| b["template"] == "invoice");
            let (status, content_type, answer) = if renders_invoice {
                let descriptor = json!({
                    "documentId": "doc_1",
                    "organizationId": "org_1",
                    "projectId": "p_1",
                    "projectSlug": "getting-started",
                    "templateId": "t_1",
                    "templateSlug": "invoice",
                    "environment": "sandbox",
                    "apiKeyId": "k_1",
                    "format": "A4",
                    "orientation": "portrait",
                    "locale": "en-US",
                    "pageCount": 1,
                    "sizeBytes": 8,
                    "metadata": {},
                    "presignedPdfUrl": format!("{origin}/storage/invoice.pdf"),
                    "expiresAt": "2026-09-29T10:00:22.000Z",
                    "createdAt": "2026-09-29T09:45:22.000Z",
                    "diagnostics": [],
                });
                ("200 OK", "application/json", descriptor.to_string())
            } else if path == "/storage/invoice.pdf" {
                ("200 OK", "application/pdf", "%PDF-1.4".to_owned())
            } else if path == "/v1/documents/doc_nohash" {
                let descriptor = json!({
                    "documentId": "doc_nohash",
                    "organizationId": "org_1",
                    "projectId": "p_1",
                    "projectSlug": "getting-started",
                    "templateId": "t_1",
                    "templateSlug": "invoice",
                    "environment": "sandbox",
                    "apiKeyId": "k_1",
                    "format": "A4",
                    "orientation": "portrait",
                    "locale": "en-US",
                    "pageCount": 1,
                    "sizeBytes": 8,
                    "metadata": {},
                    "presignedPdfUrl": format!("{origin}/storage/invoice.pdf"),
                    "expiresAt": "2026-09-29T10:00:22.000Z",
                    "createdAt": "2026-09-29T09:45:22.000Z",
                    "diagnostics": [],
                });
                ("200 OK", "application/json", descriptor.to_string())
            } else if path == "/v1/documents/doc_1/preview" {
                ("200 OK", "text/html", "<h1>Stored</h1>".to_owned())
            } else if path == "/v1/documents/doc_1/thumbnails" {
                let answer = json!({ "thumbnails": [{
                    "page": 1,
                    "width": 200,
                    "height": 283,
                    "contentType": "image/png",
                    "data": "AAAA",
                }] });
                ("200 OK", "application/json", answer.to_string())
            } else {
                let answer = json!({
                    "error": "TEMPLATE_NOT_FOUND",
                    "detail": "Template does-not-exist not found in project getting-started",
                    "requestId": "req_fake_404",
                });
                ("404 Not Found", "application/json", answer.to_string())
            };
            log.lock().unwrap().push(Seen {
                method,
                path,
                body: serde_json::from_slice(&body).unwrap_or(Value::Null),
            });
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\n\
                 X-Request-Id: req_fake_404\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{answer}",
                answer.len(),
            )
            .unwrap();
        }
    });
    (base_url, seen)
}

/// A fairing whose SDK client talks to the fake API at `base_url`.
fn fake_api_fairing(base_url: &str) -> PoliPageFairing {
    let sdk = poli_page::PoliPage::builder()
        .api_key("pp_sandbox_0123456789abcdef0123456789abcdef")
        .base_url(base_url)
        .max_retries(0)
        .build()
        .unwrap();
    PoliPageFairing::with_client(sdk)
}

async fn client(base_url: &str) -> Client {
    Client::tracked(crate::app(fake_api_fairing(base_url)))
        .await
        .unwrap()
}

/// With the error handler off, the app's own catcher answers the SDK's 404.
#[rocket::async_test]
async fn own_catchers_answer_when_the_error_handler_is_off() {
    let (base_url, _seen) = fake_api();
    let app = crate::app_with_own_catchers(fake_api_fairing(&base_url));
    let c = Client::tracked(app).await.unwrap();

    let r = c.get("/errors/not-found").dispatch().await;
    assert_eq!(r.status(), Status::NotFound);
    assert_eq!(
        r.into_string().await.unwrap(),
        r#"{ "error": "not found" }"#
    );
}

#[rocket::async_test]
async fn not_found_demo_answers_404_template_not_found() {
    let (base_url, seen) = fake_api();
    let c = client(&base_url).await;

    let r = c.get("/errors/not-found").dispatch().await;
    assert_eq!(r.status(), Status::NotFound);
    assert_eq!(
        r.content_type().unwrap().to_string(),
        "application/json; charset=utf-8"
    );
    let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
    assert_eq!(body["code"], "TEMPLATE_NOT_FOUND");
    assert_eq!(body["status"], 404);
    assert_eq!(
        body["message"],
        "Template does-not-exist not found in project getting-started"
    );
    assert_eq!(body["requestId"], "req_fake_404");

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path, "/v1/render");
    assert_eq!(
        seen[0].body,
        json!({ "project": "getting-started", "template": "does-not-exist", "data": {} })
    );
}

#[rocket::async_test]
async fn demo_renders_send_no_version() {
    let (base_url, seen) = fake_api();
    let c = client(&base_url).await;

    c.get("/render/pdf").dispatch().await;
    c.get("/render/stream").dispatch().await;
    c.post("/documents").dispatch().await;

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    for s in seen.iter() {
        assert_eq!(s.path, "/v1/render");
        assert_eq!(s.body["project"], "getting-started");
        assert_eq!(s.body["template"], "welcome");
        assert_eq!(s.body["data"], json!({ "name": "SDK Demo" }));
        assert!(s.body.get("version").is_none(), "version sent: {}", s.body);
    }
}

#[rocket::async_test]
async fn bad_version_route_is_gone() {
    let gone = ["/errors/bad-version"];
    let rocket = crate::app(PoliPageFairing::from_env());
    for route in rocket.routes() {
        assert!(
            !gone.contains(&route.uri.path().to_string().as_str()),
            "{route} is still mounted"
        );
    }

    let (base_url, seen) = fake_api();
    let c = client(&base_url).await;
    for path in gone {
        for r in [c.get(path).dispatch().await, c.post(path).dispatch().await] {
            // Rocket's own 404 page, not a 404 relayed from the API.
            assert_eq!(r.status(), Status::NotFound, "{path}");
            assert_eq!(r.content_type(), Some(ContentType::HTML), "{path}");
        }
    }
    assert!(seen.lock().unwrap().is_empty(), "the API was called");
}

#[rocket::async_test]
async fn stored_document_preview_still_works() {
    let (base_url, seen) = fake_api();
    let c = client(&base_url).await;

    let r = c.get("/documents/doc_1/preview").dispatch().await;
    assert_eq!(r.status(), Status::Ok);
    assert_eq!(
        r.headers().get_one("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(r.into_string().await.unwrap(), "<h1>Stored</h1>");
    assert_eq!(seen.lock().unwrap()[0].method, "GET");
}

#[rocket::async_test]
async fn verify_without_a_recorded_hash_answers_404_without_calling_verify() {
    let (base_url, seen) = fake_api();
    let c = client(&base_url).await;

    let r = c.get("/documents/doc_nohash/verify").dispatch().await;
    assert_eq!(r.status(), Status::NotFound);
    let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
    assert_eq!(body["code"], "PROOF_NOT_AVAILABLE");
    assert_eq!(body["status"], 404);

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "only the descriptor was fetched");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path, "/v1/documents/doc_nohash");
}

/// Starts a fake API whose render succeeds and whose presigned storage URL
/// answers `storage_status`.
fn fake_api_with_failing_storage(storage_status: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let origin = base_url.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_owned();
            let mut content_length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; content_length];
            reader.read_exact(&mut body).unwrap();
            let (status, answer) = if path == "/v1/render" {
                let descriptor = json!({
                    "documentId": "doc_1",
                    "organizationId": "org_1",
                    "projectId": "p_1",
                    "projectSlug": "getting-started",
                    "templateId": "t_1",
                    "templateSlug": "welcome",
                    "environment": "sandbox",
                    "apiKeyId": "k_1",
                    "format": "A4",
                    "orientation": "portrait",
                    "locale": "en-US",
                    "pageCount": 1,
                    "sizeBytes": 10,
                    "metadata": {},
                    "presignedPdfUrl": format!("{origin}/storage/doc_1.pdf"),
                    "expiresAt": "2026-09-29T10:00:22.000Z",
                    "createdAt": "2026-09-29T09:45:22.000Z",
                    "diagnostics": [],
                });
                ("200 OK", descriptor.to_string())
            } else {
                (storage_status, "<Error>AccessDenied</Error>".to_owned())
            };
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len(),
            )
            .unwrap();
        }
    });
    base_url
}

/// A download that fails before the PDF stream exists is answered by the
/// error handler: JSON, none of the PDF headers.
#[rocket::async_test]
async fn stream_download_failure_answers_json_without_pdf_headers() {
    let base_url = fake_api_with_failing_storage("403 Forbidden");
    let c = client(&base_url).await;

    let r = c.get("/render/stream").dispatch().await;
    assert_eq!(r.status(), Status::Forbidden);
    assert_eq!(
        r.headers().get_one("content-type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.headers().get_one("content-disposition"), None);
    let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
    assert_eq!(
        body,
        json!({
            "code": "DOWNLOAD_FAILED",
            "message": "Failed to download PDF: HTTP 403",
            "status": 403,
            "requestId": null,
        })
    );
}

/// The stream route makes the SDK call before it builds the PDF responder,
/// so a render error is answered as JSON, not after a committed 200 PDF.
#[rocket::async_test]
async fn stream_render_error_answers_json_before_any_pdf_header() {
    let (base_url, _seen) = fake_api();
    let c = client(&base_url).await;

    let r = c.get("/render/stream").dispatch().await;
    assert_eq!(r.status(), Status::NotFound);
    assert_eq!(
        r.headers().get_one("content-type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.headers().get_one("content-disposition"), None);
    let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
    assert_eq!(body["code"], "TEMPLATE_NOT_FOUND");
    assert_eq!(body["status"], 404);
}

/// The four render routes, as (method, path) pairs.
const RENDER_ROUTES: [(&str, &str); 4] = [
    ("GET", "/render/pdf"),
    ("GET", "/render/stream"),
    ("POST", "/render/file"),
    ("POST", "/documents"),
];

async fn dispatch<'a>(c: &'a Client, method: &str, uri: &str) -> LocalResponse<'a> {
    match method {
        "GET" => c.get(uri.to_owned()).dispatch().await,
        _ => c.post(uri.to_owned()).dispatch().await,
    }
}

/// Every render route reads `project`, `template` and `name` from the query
/// and sends them to the SDK; a missing parameter keeps its default.
#[rocket::async_test]
async fn render_routes_take_project_template_and_name_from_the_query() {
    let cases = [
        (
            "",
            json!({ "project": "getting-started", "template": "welcome", "data": { "name": "SDK Demo" } }),
        ),
        (
            "?name=Ada",
            json!({ "project": "getting-started", "template": "welcome", "data": { "name": "Ada" } }),
        ),
        (
            "?project=other&template=receipt&name=Ada%20Lovelace",
            json!({ "project": "other", "template": "receipt", "data": { "name": "Ada Lovelace" } }),
        ),
        (
            "?template=does-not-exist",
            json!({ "project": "getting-started", "template": "does-not-exist", "data": { "name": "SDK Demo" } }),
        ),
        (
            "?project=&template=&name=",
            json!({ "project": "getting-started", "template": "welcome", "data": { "name": "SDK Demo" } }),
        ),
    ];
    for (method, path) in RENDER_ROUTES {
        for (query, expected) in &cases {
            let (base_url, seen) = fake_api();
            let c = client(&base_url).await;
            dispatch(&c, method, &format!("{path}{query}")).await;
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 1, "{method} {path}{query}");
            assert_eq!(seen[0].path, "/v1/render", "{method} {path}{query}");
            assert_eq!(&seen[0].body, expected, "{method} {path}{query}");
        }
    }
}

/// An unknown template in the query is the API's 404 `TEMPLATE_NOT_FOUND`,
/// answered as JSON by every render route.
#[rocket::async_test]
async fn render_routes_answer_404_for_an_unknown_template_in_the_query() {
    for (method, path) in RENDER_ROUTES {
        let (base_url, _seen) = fake_api();
        let c = client(&base_url).await;
        let r = dispatch(&c, method, &format!("{path}?template=does-not-exist")).await;
        assert_eq!(r.status(), Status::NotFound, "{method} {path}");
        assert_eq!(
            r.headers().get_one("content-type"),
            Some("application/json; charset=utf-8"),
            "{method} {path}"
        );
        let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
        assert_eq!(body["code"], "TEMPLATE_NOT_FOUND", "{method} {path}");
        assert_eq!(body["status"], 404, "{method} {path}");
    }
}

/// The download is named after the template in the query (the fake API
/// renders only `invoice`).
#[rocket::async_test]
async fn pdf_routes_name_the_download_after_the_template() {
    for path in ["/render/pdf", "/render/stream"] {
        let (base_url, _seen) = fake_api();
        let c = client(&base_url).await;
        let r = c.get(format!("{path}?template=invoice")).dispatch().await;
        assert_eq!(r.status(), Status::Ok, "{path}");
        assert_eq!(
            r.headers().get_one("content-disposition"),
            Some(r#"inline; filename="invoice.pdf""#),
            "{path}"
        );
    }
}

/// Thumbnails send the SDK only the `shortSide` and `format` the query has; the
/// API validates the short side's range. The deprecated `width` is ignored.
#[rocket::async_test]
async fn thumbnails_pass_short_side_and_format_to_the_sdk() {
    let cases = [
        ("", json!({})),
        (
            "?shortSide=64",
            json!({ "thumbnails": { "shortSide": 64 } }),
        ),
        (
            "?shortSide=1200&format=webp",
            json!({ "thumbnails": { "shortSide": 1200, "format": "webp" } }),
        ),
        (
            "?shortSide=1500",
            json!({ "thumbnails": { "shortSide": 1500 } }),
        ),
        ("?format=png", json!({ "thumbnails": { "format": "png" } })),
        (
            "?format=jpeg&shortSide=300",
            json!({ "thumbnails": { "shortSide": 300, "format": "jpeg" } }),
        ),
        (
            "?width=300&format=png",
            json!({ "thumbnails": { "format": "png" } }),
        ),
    ];
    for (query, expected) in cases {
        let (base_url, seen) = fake_api();
        let c = client(&base_url).await;
        let r = c
            .get(format!("/documents/doc_1/thumbnails{query}"))
            .dispatch()
            .await;
        assert_eq!(r.status(), Status::Ok, "{query}");
        let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
        assert_eq!(body[0]["page"], 1, "{query}");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "{query}");
        assert_eq!(seen[0].path, "/v1/documents/doc_1/thumbnails", "{query}");
        assert_eq!(seen[0].body, expected, "{query}");
    }
}

/// A `shortSide` that is not a `u32` or an unknown `format` answers 400 with a
/// JSON body, and the API is not called.
#[rocket::async_test]
async fn thumbnails_reject_bad_short_side_and_format_with_a_400_json_body() {
    // Not an integer: the message the API contract's case expects.
    let integer = "shortSide must be an integer";
    let range = "shortSide must be an integer from 0 to 4294967295";
    let cases = [
        ("?shortSide=abc", integer),
        ("?shortSide=1.5", integer),
        ("?shortSide=", integer),
        // Outside `u32`: the message names the bounds.
        ("?shortSide=-5", range),
        ("?shortSide=4294967296", range),
        // Past `i64` in either direction: still an integer.
        ("?shortSide=9223372036854775808", range),
        ("?shortSide=-9223372036854775809", range),
        ("?format=gif", "format must be png, jpeg or webp"),
        ("?format=PNG", "format must be png, jpeg or webp"),
    ];
    for (query, message) in cases {
        let (base_url, seen) = fake_api();
        let c = client(&base_url).await;
        let r = c
            .get(format!("/documents/doc_1/thumbnails{query}"))
            .dispatch()
            .await;
        assert_eq!(r.status(), Status::BadRequest, "{query}");
        assert_eq!(
            r.headers().get_one("content-type"),
            Some("application/json; charset=utf-8"),
            "{query}"
        );
        assert_eq!(
            r.headers().get_one("cache-control"),
            Some("private, no-store"),
            "{query}"
        );
        let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
        assert_eq!(body["code"], "VALIDATION_ERROR", "{query}");
        assert_eq!(body["status"], 400, "{query}");
        assert_eq!(body.get("requestId"), Some(&Value::Null), "{query}");
        assert_eq!(body["message"], message, "{query}");
        assert!(
            seen.lock().unwrap().is_empty(),
            "{query}: the API was called"
        );
    }
}

/// The folder the kit and the manifest are served from.
const STATIC_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/static");

/// The source of every route file a manifest `code` is copied from.
const HANDLER_SOURCES: [&str; 4] = [
    include_str!("routes/auth.rs"),
    include_str!("routes/render.rs"),
    include_str!("routes/documents.rs"),
    include_str!("routes/errors.rs"),
];

fn manifest() -> Value {
    let path = format!("{STATIC_DIR}/demo-manifest.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The version `poli-page` is pinned to in the app's `Cargo.lock`.
fn pinned_poli_page_version() -> String {
    let lock = include_str!("../Cargo.lock");
    let package = lock
        .split("[[package]]")
        .find(|p| p.contains("name = \"poli-page\"\n"))
        .unwrap();
    package
        .lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .unwrap()
        .trim_end_matches('"')
        .to_owned()
}

/// Whether a lockfile's `poli-page` entry agrees with the `sdk.pin` commit.
/// A release takes the SDK from crates.io (scripts/check-release-versions.sh):
/// there is no commit to compare then.
fn agrees_with_sdk_pin(package: &str, pin: &str) -> bool {
    package.contains(&format!("#{pin}\"")) || package.contains("source = \"registry+")
}

#[test]
fn only_a_git_sdk_is_held_to_sdk_pin() {
    for (source, agrees) in [
        (
            "git+https://github.com/poli-page/sdk-rust?rev=abc#abc",
            true,
        ),
        (
            "git+https://github.com/poli-page/sdk-rust?rev=def#def",
            false,
        ),
        (
            "registry+https://github.com/rust-lang/crates.io-index",
            true,
        ),
    ] {
        let package = format!("source = \"{source}\"\n");
        assert_eq!(agrees_with_sdk_pin(&package, "abc"), agrees, "{source}");
    }
}

#[test]
fn sdk_pin_names_the_commit_both_lockfiles_build() {
    let pin = include_str!("../../sdk.pin").trim();
    for lock in [
        include_str!("../Cargo.lock"),
        include_str!("../../Cargo.lock"),
    ] {
        let package = lock
            .split("[[package]]")
            .find(|p| p.contains("name = \"poli-page\"\n"))
            .unwrap();
        assert!(agrees_with_sdk_pin(package, pin), "not {pin}: {package}");
    }
}

#[rocket::async_test]
async fn stored_document_answers_the_id_the_kit_reads() {
    let (base_url, _seen) = fake_api();
    let c = client(&base_url).await;

    let r = c.post("/documents?template=invoice").dispatch().await;
    assert_eq!(r.status(), Status::Ok);
    let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
    // The kit unlocks the document calls from `id` (poli-demo/demo.js).
    assert_eq!(body["id"], "doc_1");
    assert_eq!(body["documentId"], "doc_1");
}

#[rocket::async_test]
async fn root_answers_the_kit_page_and_the_manifest_is_served() {
    let (base_url, _seen) = fake_api();
    let c = client(&base_url).await;

    let r = c.get("/").dispatch().await;
    assert_eq!(r.status(), Status::Ok);
    let page = r.into_string().await.unwrap();
    assert!(page.contains(r#"<base href="/poli-demo/" />"#));
    assert!(!page.contains("Rocket demo"));

    let r = c.get("/poli-demo/demo.js").dispatch().await;
    assert_eq!(r.status(), Status::Ok);

    let r = c.get("/demo-manifest.json").dispatch().await;
    assert_eq!(r.status(), Status::Ok);
    assert_eq!(r.content_type().unwrap().to_string(), "application/json");
    let body: Value = serde_json::from_str(&r.into_string().await.unwrap()).unwrap();
    assert_eq!(body, manifest());
}

#[test]
fn manifest_names_the_app_and_every_route() {
    let manifest = manifest();
    assert_eq!(manifest["framework"], "Rocket");
    assert_eq!(manifest["package"], "poli-page");
    assert_eq!(manifest["docs"], "https://poli-page.github.io/rocketrs/");
    let routes: Vec<_> = manifest["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            format!(
                "{} {}",
                c["method"].as_str().unwrap(),
                c["route"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(
        routes,
        [
            "GET /render/pdf",
            "GET /render/preview",
            "GET /render/stream",
            "POST /render/file",
            "POST /documents",
            "GET /documents/{id}",
            "GET /documents/{id}/preview",
            "GET /documents/{id}/thumbnails",
            "GET /documents/{id}/proof",
            "GET /documents/{id}/verify",
            "GET /me",
            "DELETE /documents/{id}",
            "GET /errors/not-found",
        ]
    );
}

#[test]
fn manifest_code_is_the_handlers_own_and_version_is_the_pinned_one() {
    let manifest = manifest();
    assert_eq!(manifest["version"], pinned_poli_page_version());

    let sources: Vec<_> = HANDLER_SOURCES.iter().map(|s| normalized(s)).collect();
    for call in manifest["calls"].as_array().unwrap() {
        let code = normalized(call["code"].as_str().unwrap());
        assert!(
            sources.iter().any(|source| source.contains(&code)),
            "{}: its code is in no handler: {code}",
            call["id"]
        );
    }
}

/// The kit draws a field from its own `FIELDS` table: a name it does not have
/// breaks the call's form.
#[test]
fn manifest_fields_are_ones_the_kit_draws() {
    let kit = include_str!("../static/poli-demo/demo.js");
    let (_, fields) = kit.split_once("const FIELDS = {").unwrap();
    let (fields, _) = fields.split_once("\n};").unwrap();
    for call in manifest()["calls"].as_array().unwrap() {
        for name in call["fields"].as_array().unwrap() {
            let entry = format!("\n\t{}: {{", name.as_str().unwrap());
            assert!(
                fields.contains(&entry),
                "{}: no kit field {name}",
                call["id"]
            );
        }
    }
}

#[test]
fn manifest_lists_whoami_under_identity() {
    let manifest = manifest();
    let whoami = manifest["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|call| call["id"] == "auth-whoami")
        .unwrap();
    assert_eq!(whoami["group"], "Identity");
}

#[test]
fn poli_demo_files_match_their_stamp() {
    use sha2::{Digest, Sha256};

    let dir = format!("{STATIC_DIR}/poli-demo");
    let stamp: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/STAMP.json")).unwrap())
            .unwrap();
    let files = stamp["files"].as_object().unwrap();
    assert!(!files.is_empty());
    for (file, expected) in files {
        let digest = Sha256::digest(std::fs::read(format!("{dir}/{file}")).unwrap());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            expected.as_str().unwrap(),
            hex,
            "{file} differs from STAMP.json"
        );
    }
}

#[rocket::async_test]
async fn a_fairing_configured_in_code_ignites_the_app() {
    let fairing = crate::fairing_with_timeout("pp_sandbox_0123456789abcdef0123456789abcdef");
    Client::tracked(crate::app(fairing)).await.unwrap();
}

/// The repository root, where the README and the docs site live.
const REPO_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

fn repo_file(path: &str) -> String {
    std::fs::read_to_string(format!("{REPO_DIR}/{path}")).unwrap()
}

/// What `from` (`<file>#<region>`) names: the lines between `// region: <region>`
/// and `// endregion: <region>`, as `docs/src/components/Snippet.astro` reads them.
fn region(from: &str) -> String {
    let (file, name) = from.split_once('#').unwrap();
    let source = repo_file(file);
    source
        .split_once(&format!("// region: {name}\n"))
        .and_then(|(_, rest)| rest.split_once(&format!("// endregion: {name}\n")))
        .unwrap_or_else(|| panic!("{file} has no region {name}"))
        .0
        .to_owned()
}

/// A README cannot import a file: each of its Rust blocks is a copy of the
/// region the comment above it names.
#[test]
fn readme_rust_blocks_are_the_example_apps() {
    let readme = repo_file("README.md");
    let parts: Vec<_> = readme.split("```rust\n").collect();
    assert!(parts.len() > 1, "README.md shows no Rust code");
    for pair in parts.windows(2) {
        let from = pair[0]
            .strip_suffix(" -->\n")
            .and_then(|before| before.rsplit_once("\n<!-- snippet: "))
            .unwrap_or_else(|| panic!("README.md: a Rust block has no snippet comment"))
            .1;
        let block = pair[1].split_once("```\n").unwrap().0;
        assert_eq!(
            block,
            region(from),
            "README.md: the copy of {from} is stale"
        );
    }
}

/// The docs pages hold no Rust of their own: they render the app's regions.
#[test]
fn docs_pages_render_the_example_apps_code() {
    for page in [
        "concepts/client-access",
        "concepts/configuration",
        "concepts/responses",
        "getting-started/install",
        "getting-started/quick-start",
        "production/errors",
        "production/observability",
        "production/testing",
    ] {
        let text = repo_file(&format!("docs/src/content/docs/{page}.mdx"));
        assert!(!text.contains("```rust"), "{page}: an inline Rust block");
        let snippets: Vec<_> = text.split("<Snippet from=\"").skip(1).collect();
        assert!(!snippets.is_empty(), "{page}: no snippet");
        for snippet in snippets {
            region(snippet.split_once('"').unwrap().0);
        }
    }
}

/// The API page lists the crate's declarations as inline code: each is one
/// the file of its section's type declares, so a changed signature fails here.
#[test]
fn api_page_signatures_are_the_crates() {
    let page = repo_file("docs/src/content/docs/reference/api.mdx");
    assert!(!page.contains("```"), "reference/api: a code block");
    let mut checked = 0;
    for (item, file) in [
        ("PoliPageFairing", "fairing"),
        ("PoliPageClient", "state"),
        ("PoliPage", "state"),
        ("PdfResponse", "responses/pdf"),
        ("PreviewResponse", "responses/preview"),
        ("DocumentRedirect", "responses/redirect"),
        ("PoliPageError", "errors"),
    ] {
        // `mut self` is how the body takes `self`, not part of the signature;
        // `&mut self` is, and stays.
        let source =
            normalized(&repo_file(&format!("src/{file}.rs"))).replace("(mut self", "(self");
        let (_, rest) = page.split_once(&format!("\n## {item}\n")).unwrap();
        let signatures = inline_signatures(rest.split("\n## ").next().unwrap());
        assert!(
            !signatures.is_empty(),
            "reference/api: {item} has no signature"
        );
        for signature in &signatures {
            assert!(
                source.contains(&format!("{signature} {{"))
                    || source.contains(&format!("{signature};")),
                "reference/api: src/{file}.rs does not declare `{signature}`"
            );
        }
        checked += signatures.len();
    }
    assert_eq!(
        checked,
        inline_signatures(&page).len(),
        "reference/api: a signature outside the sections checked above"
    );
}

/// The inline code spans of `markdown` that are Rust declarations.
fn inline_signatures(markdown: &str) -> Vec<&str> {
    markdown
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|code| code.starts_with("pub ") || code.starts_with("impl "))
        .collect()
}
