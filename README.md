# poli-page-rocket

[![Crates.io](https://img.shields.io/crates/v/poli-page-rocket?style=flat&logo=rust&logoColor=ffffff&label=Crates.io)](https://crates.io/crates/poli-page-rocket)
[![Downloads](https://img.shields.io/crates/d/poli-page-rocket?style=flat&logo=rust&logoColor=ffffff&label=Downloads)](https://crates.io/crates/poli-page-rocket)
[![Ci](https://img.shields.io/github/actions/workflow/status/poli-page/rocketrs/ci.yml?branch=main&style=flat&logo=githubactions&logoColor=ffffff&label=Ci)](https://github.com/poli-page/rocketrs/actions/workflows/ci.yml)
[![Codeql](https://img.shields.io/github/actions/workflow/status/poli-page/rocketrs/codeql.yml?branch=main&style=flat&logo=github&logoColor=ffffff&label=Codeql)](https://github.com/poli-page/rocketrs/actions/workflows/codeql.yml)
[![Coverage](https://img.shields.io/codecov/c/github/poli-page/rocketrs?style=flat&logo=codecov&logoColor=ffffff&label=Coverage)](https://codecov.io/gh/poli-page/rocketrs)
[![Msrv](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2Fpoli-page%2Frocketrs%2Fmain%2FCargo.toml&query=%24.package.rust-version&prefix=v&style=flat&logo=rust&logoColor=ffffff&label=Msrv)](https://www.rust-lang.org/)
[![Rocket](https://img.shields.io/badge/Rocket-0.5-blue?style=flat&logo=rocket&logoColor=ffffff)](https://rocket.rs/)
[![Lint](https://img.shields.io/badge/Lint-clippy-blue?style=flat&logo=rust&logoColor=ffffff)](https://github.com/rust-lang/rust-clippy)
[![Deps](https://img.shields.io/badge/Deps-up%20to%20date-brightgreen?style=flat&logo=rust&logoColor=ffffff)](https://deps.rs/repo/github/poli-page/rocketrs)
[![Docs](https://img.shields.io/badge/Docs-online-brightgreen?style=flat&logo=readthedocs&logoColor=ffffff)](https://poli-page.github.io/rocketrs/)
[![License](https://img.shields.io/github/license/poli-page/rocketrs?style=flat&logo=gnu&logoColor=ffffff&label=License)](LICENSE)

> Render Poli Page documents as Rocket responders.

→ **Documentation**: https://poli-page.github.io/rocketrs/

## About

You attach a fairing, the SDK client lands in Rocket's managed state, and your routes return `Responder` types that carry the conventional PDF, preview, and redirect headers. The crate is a thin veneer over the official [`poli-page`] SDK — it does not reimplement transport, retries, or error classification.

**When to use this:**

- You write Rocket 0.5 routes and want to return PDFs without hand-rolling `Content-Disposition` or `Cache-Control`.
- You want SDK retry and error events bridged to `tracing` under a known target.
- You want the `?` operator in routes to produce JSON error responses with the wire status, through an error handler that is on by default.

**When not to:**

- You need a global Rocket catcher that swallows every SDK error type from every route — opt-in `Result<T, PoliPageError>` is the supported shape.
- You target Rocket 0.4 or earlier.

## Requirements

- Rust `1.93` or newer (MSRV)
- Rocket `0.5`
- [`poli-page`] `0.17`: `0.17.0` or newer within `0.17` (`poli-page = "0.17"`)

## Install

```bash
cargo add poli-page-rocket poli-page@0.17 rocket
```

Set the API key before booting Rocket. Grab one from the [Poli Page dashboard](https://app.poli.page/settings/api-keys). A key is `pp_{environment}_{32 lowercase hex}` and belongs to one environment of your organization, which decides how its renders are treated ("Counted" means the render counts toward the organization's monthly PDF quota):

| Environment                           | Key            | Watermark | Counted |
| ------------------------------------- | -------------- | --------- | ------- |
| `sandbox` (every org)                 | `pp_sandbox_…` | yes       | no      |
| `live` (every org, deletable on Pro+) | `pp_live_…`    | no        | yes     |
| created on Pro+ (e.g. `staging`)      | `pp_staging_…` | no        | yes     |

```bash
# .env (loaded by your host application, not by this crate)
POLI_PAGE_API_KEY=pp_sandbox_xxx
```

The fairing only requires the key to be set and non-empty: the Poli Page API is the only authority on keys. A key that does not match `pp_{environment}_{32 lowercase hex}` logs one warning under the `poli_page_rocket` target (it names the expected format and shows no part of the key, not even its `pp_{environment}_` part), and Rocket ignites anyway, letting the API answer (`401 INVALID_API_KEY`, or `401 MISSING_API_KEY` for a value without `pp_`).

The crate reads from `std::env` only. The example app loads a `.env` file via [`dotenvy`](https://crates.io/crates/dotenvy); your application is free to do the same.

## Quick start

These are the [example app](example-app/)'s own lines, which the API contract tests run. `GET /render/pdf` takes the client from managed state and returns a `PdfResponse`:

<!-- snippet: example-app/src/routes/render.rs#render-pdf -->
```rust
use poli_page::RenderInput;
use poli_page_rocket::{PdfResponse, PoliPageClient, PoliPageError, PreviewResponse};
use rocket::serde::json::Json;
use rocket::{get, post, FromForm, State};
use serde::Serialize;
use serde_json::json;

/// The query parameters every render route reads. A missing or empty
/// parameter keeps its default: `getting-started`, `welcome`, `SDK Demo`.
#[derive(FromForm)]
pub struct DemoParams {
    project: Option<String>,
    template: Option<String>,
    name: Option<String>,
}

impl DemoParams {
    /// The SDK input: `{ project, template, data: { name } }`.
    pub fn input(self) -> RenderInput {
        let or = |value: Option<String>, default: &str| {
            value
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.to_owned())
        };
        RenderInput {
            project: or(self.project, "getting-started"),
            template: or(self.template, "welcome"),
            data: json!({ "name": or(self.name, "SDK Demo") }),
            ..Default::default()
        }
    }
}

#[get("/render/pdf?<params..>")]
pub async fn pdf(
    params: DemoParams,
    client: &State<PoliPageClient>,
) -> Result<PdfResponse, PoliPageError> {
    let input = params.input();
    let filename = format!("{}.pdf", input.template);
    let bytes = client.render().pdf(input).await?;
    Ok(PdfResponse::bytes(bytes).filename(filename).inline())
}
```

The app attaches the fairing and mounts its routes. Its `main.rs` launches `rocket()`; in your own crate, `#[rocket::launch]` on that function does the same:

<!-- snippet: example-app/src/lib.rs#app -->
```rust
use poli_page_rocket::PoliPageFairing;
use rocket::fs::{relative, FileServer};
use rocket::{Build, Rocket};

pub mod routes;

/// The demo app: every route, mounted on a Rocket that `fairing` gives its
/// SDK client. The fairing's error handler answers the routes' SDK errors.
#[must_use]
pub fn app(fairing: PoliPageFairing) -> Rocket<Build> {
    rocket::build()
        .attach(fairing)
        .mount(
            "/",
            rocket::routes![
                routes::demo::index,
                routes::demo::manifest,
                routes::render::pdf,
                routes::render::preview,
                routes::render::stream,
                routes::render::file,
                routes::documents::create,
                routes::documents::get,
                routes::documents::delete,
                routes::documents::thumbnails,
                routes::documents::preview,
                routes::documents::proof,
                routes::documents::verify,
                routes::auth::whoami,
                routes::errors::not_found,
            ],
        )
        .mount(
            "/poli-demo",
            FileServer::from(relative!("static/poli-demo")),
        )
}

/// The app as the binary runs it: the SDK client is configured from
/// `POLI_PAGE_API_KEY` and the other `POLI_PAGE_*` variables.
#[must_use]
pub fn rocket() -> Rocket<Build> {
    app(PoliPageFairing::from_env())
}
```

## Configuration

`PoliPageFairing::from_env()` reads the variables below. To configure programmatically, pass a `poli_page::PoliPageBuilder` to `PoliPageFairing::new(builder)`, or wrap an existing client with `PoliPageFairing::with_client(client)`. `from_env` and `new` install the crate's `tracing` hooks: `new` sets them on your builder, replacing any `on_retry` or `on_error` it carries. For your own hooks, build the client and pass it to `with_client`, which keeps it as built.

Every constructor also turns on the [error handler](#error-handler); chain `.error_handler(false)` to turn it off.

| Variable | Purpose | Default |
|---|---|---|
| `POLI_PAGE_API_KEY` | API key, `pp_{environment}_{32 lowercase hex}` (required and non-empty; e.g. `pp_sandbox_…`) | — |
| `POLI_PAGE_BASE_URL` | Override the API base URL | `https://api.poli.page` |
| `POLI_PAGE_TIMEOUT_SECS` | Per-attempt timeout, in seconds. It also bounds the PDF download from storage (`render().pdf`: the whole download; `render().pdf_stream`: each wait for data). A download that outlasts it fails with `DOWNLOAD_FAILED` and no status, which the error handler answers with `500`, not `504`. | `60` |
| `POLI_PAGE_MAX_RETRIES` | Retry budget for `5xx` and `429` (never `4xx`) | `2` |
| `POLI_PAGE_RETRY_DELAY_MS` | Initial retry delay, in milliseconds (exponential backoff) | `500` |

To configure in code, hand `PoliPageFairing::new` a builder, as the example app does here:

<!-- snippet: example-app/src/lib.rs#builder -->
```rust
/// A fairing configured in code instead of from the `POLI_PAGE_*` variables,
/// here with a shorter per-attempt timeout.
pub fn fairing_with_timeout(api_key: &str) -> PoliPageFairing {
    let builder = poli_page::PoliPage::builder()
        .api_key(api_key)
        .timeout(std::time::Duration::from_secs(30));
    PoliPageFairing::new(builder)
}
```

## API at a glance

| Symbol | Purpose |
|---|---|
| `PoliPageFairing` | Rocket fairing; builds the SDK client at ignite and inserts it into managed state. |
| `PoliPageClient` | Newtype wrapping `poli_page::PoliPage`; resolved via `&State<PoliPageClient>`. |
| `PoliPage<'_>` | Optional request guard that yields `&poli_page::PoliPage`. |
| `PdfResponse` | `Responder` for PDF bytes or chunked streams, with RFC 5987 `Content-Disposition`. |
| `PreviewResponse` | `Responder` for the stored HTML of a rendered document (`documents.preview`), or any HTML `String`. |
| `DocumentRedirect` | `Responder` that issues a 302 (or 308 via `.permanent()`) to a presigned URL. |
| `PoliPageError` | Newtype around `poli_page::Error`; its `Responder` impl is the error handler. |

Full reference: [docs.rs/poli-page-rocket](https://docs.rs/poli-page-rocket).

## Error handler

Routes return `Result<T, PoliPageError>`, and `?` converts the SDK's `poli_page::Error`. The `PoliPageError` responder is the crate's error handler, and it is **on by default** as soon as the fairing is attached. It answers:

- **Status:** the `status` of the SDK's `Error::to_payload()`: the API's status for an API error, `502` for `invalid_response` (a 2xx answer whose body is not JSON, such as a proxy's HTML page), `503` for `network_error`, `504` for `timeout`, or `500` when the payload has no status (for example `invalid_options`, `io_error` from `render_to_file`, `DOWNLOAD_FAILED` without a storage status, or `INTERNAL_ERROR` with no response).
- **Body:** exactly `to_payload()` as JSON, `{ "code", "message", "status", "requestId" }`. `status` and `requestId` are `null` when unknown.
- **Headers:** `Content-Type: application/json; charset=utf-8` and `Cache-Control: private, no-store`.

```json
{
  "code": "TEMPLATE_NOT_FOUND",
  "message": "Template 'does-not-exist' not found in project 'getting-started'.",
  "status": 404,
  "requestId": "req_123"
}
```

The example app's `GET /errors/not-found` renders a template that does not exist: `?` turns the SDK error into the answer above.

<!-- snippet: example-app/src/routes/errors.rs#not-found -->
```rust
use poli_page::RenderInput;
use poli_page_rocket::{PoliPageClient, PoliPageError};
use rocket::{get, State};
use serde_json::json;

/// Renders a template that does not exist: the API answers
/// `404 TEMPLATE_NOT_FOUND`, the SDK returns `Error::NotFound`, and the
/// crate's `PoliPageError` responder turns it into a typed JSON `404`
/// carrying `code`, `status`, `message` and `requestId`.
#[get("/errors/not-found")]
pub async fn not_found(client: &State<PoliPageClient>) -> Result<&'static str, PoliPageError> {
    client
        .render()
        .pdf(RenderInput {
            project: "getting-started".into(),
            template: "does-not-exist".into(),
            data: json!({}),
            ..Default::default()
        })
        .await?;
    Ok("unreachable")
}
```

### Turning it off

Chain `.error_handler(false)` on any constructor, for example `PoliPageFairing::from_env().error_handler(false)`. With the handler off, the responder writes no body: it hands the same status to Rocket's catchers, so your own `#[catch(...)]` handlers (or Rocket's default HTML pages) answer. To build your own body instead, match on the `poli_page::Error` in the route.

## Example app

A self-contained Rocket 0.5 binary lives in [`example-app/`](example-app/). It covers the SDK demo steps and ships a standalone `render_to_file` binary for SDK demo step 3. Next to the demo explorer at `GET /`, it serves:

| Method | Path | SDK call |
| --- | --- | --- |
| `GET` | `/render/pdf` | `render().pdf` |
| `GET` | `/render/preview` | `render().preview` |
| `GET` | `/render/stream` | `render().pdf_stream` |
| `POST` | `/render/file` | `poli_page::render_to_file` |
| `POST` | `/documents` | `render().document` |
| `GET` | `/documents/{id}` | `documents().get` |
| `GET` | `/documents/{id}/preview` | `documents().preview` |
| `GET` | `/documents/{id}/thumbnails` | `documents().thumbnails` |
| `GET` | `/documents/{id}/proof` | `documents().proof` |
| `GET` | `/documents/{id}/verify` | `documents().get`, then `documents().verify` |
| `DELETE` | `/documents/{id}` | `documents().delete` |
| `GET` | `/me` | `auth.whoami` |
| `GET` | `/errors/not-found` | `render().pdf` of a missing template |

```bash
cd example-app
POLI_PAGE_API_KEY=pp_sandbox_... cargo run --bin example-app
# open http://localhost:8000
```

## Going further

- Streaming — forward `PdfResponse::stream` from `client.render().pdf_stream(...)` with `Transfer-Encoding: chunked`.
- Observability — with `from_env` and `new`, the fairing's hooks bridge SDK `on_retry` and `on_error` events to `tracing` under the `poli_page_rocket` target.
- [API reference](https://docs.rs/poli-page-rocket) — every public symbol with its type signature and documentation.

## Compatibility

| `poli-page-rocket` | Rocket | Rust (MSRV) | `poli-page` SDK |
|---|---|---|---|
| `0.17.x` | `0.5` | `1.93` | `0.17` |
| `0.15.x` | `0.5` | `1.93` | `0.15` |
| `0.13.x` | `0.5` | `1.93` | `0.13` |

Rocket `0.5` is the only stable line at the time of writing. MSRV is bumped at most once per minor release.

## Contributing

Run the checks CI runs, in the crate and in `example-app/`:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo doc --no-deps
cd example-app && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo build --bins && cargo test
```

### Contract tests

`example-app/tests/contract.rs` runs the `impl` cases of the [Poli Page API contract](https://github.com/poli-page/api-contract) against the example app: for each case, a local mock server answers as the API would, the app's SDK points at it, and the test compares the app's answer and the SDK's requests with the case. CI runs them against the contract commit `api-contract.pin` names, with the `poli-page` SDK built from the commit in `sdk.pin`. Locally:

```bash
cd example-app
POLI_CONTRACT=<path to contract.json> cargo test --test contract
```

Every `impl` case must pass, and the suite fails without `POLI_CONTRACT`.

The same suite checks that the calls of `example-app/static/demo-manifest.json` are the contract's demo routes (`implDemo`), plus `POST /render/file` and `GET /errors/not-found`, no more and no less. It downloads the contract repository's `check-consumer.py` at the commit `api-contract.pin` names, so it needs `curl`, `python3` and network access.

It also runs `check-consumer.py docs`, which fails when this README or the docs site leaves out a demo route, or when `api-contract.pin` moved since the last release with no "Unreleased" entry in the CHANGELOG. It reads the release tags, so it needs a full clone (CI fetches the history itself).

The docs pages render regions of the example app (`// region: <name>`), and the Rust blocks of this README are copies of them, each under a `<!-- snippet: <file>#<name> -->` comment. `cargo test` in `example-app/` fails when a copy is stale: paste the region again.

## License

[MIT](LICENSE) © Poli Page

[`poli-page`]: https://crates.io/crates/poli-page
