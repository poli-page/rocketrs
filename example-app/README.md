# poli-page-rocket-example-app

Self-contained Rocket 0.5 demo for `poli-page-rocket`. Covers every SDK demo step through its HTTP routes plus a standalone `render_to_file` binary.

## Run

```bash
POLI_PAGE_API_KEY=pp_sandbox_...your-key... cargo run --bin example-app
```

Then open <http://localhost:8000> — the demo explorer: pick a call, edit its fields, run it and see the handler's SDK call and the result.

Alternatively, put the variables in a `.env` file in the directory you run it from (it is gitignored): `main.rs` calls `dotenvy::from_path(".env")`, so they load automatically. Shell-exported variables always win.

## Standalone binary — SDK demo step 3

```bash
cargo run --bin render_to_file
# Writes /tmp/poli-page-rocketrs-demo.pdf
```

## Quick start binary

`src/bin/quick_start.rs` is the one-route app the crate README and the docs show:

```bash
POLI_PAGE_API_KEY=pp_sandbox_... cargo run --bin quick_start
# open http://localhost:8000/render/pdf
```

## Routes

| Method | Path | Returns |
|---|---|---|
| GET | `/` | The demo explorer (the shared Poli Page demo page, served from `static/poli-demo/`) |
| GET | `/demo-manifest.json` | The calls the explorer lists, each with its handler's SDK call |
| GET | `/render/pdf` | `PdfResponse::bytes` |
| GET | `/render/preview` | `PreviewResponse` after `render().preview` (HTML, nothing stored) |
| GET | `/render/stream` | `PdfResponse::stream` |
| POST | `/render/file` | `Json` `{ path, sizeBytes }` after `poli_page::render_to_file` |
| POST | `/documents` | `Json`: the descriptor's fields (`documentId`, `pageCount`, `sizeBytes`, `presignedPdfUrl`, …) and `id` after `render().document` (`id` is the key the demo explorer reads, the same value as `documentId`) |
| GET | `/documents/<id>` | `DocumentRedirect` (302 → presigned S3 URL; the explorer page fetches it from the browser, where S3's missing CORS headers make it show `Failed`: call it with `curl -L` or open it in a tab) |
| GET | `/documents/<id>/preview` | `PreviewResponse` |
| GET | `/documents/<id>/thumbnails` | `Json<Vec<Thumbnail>>`; optional `shortSide` (an integer: the short side of each page in pixels; the API validates its range) and `format` (`png`, `jpeg`, `webp`), each sent only when the query has it; a `shortSide` that is not an integer from 0 to 4294967295 or another `format` answers `400` JSON |
| GET | `/documents/<id>/proof` | `Json` `{ jws, proof }` after `documents().proof` (the signed proof of the stored PDF) |
| GET | `/documents/<id>/verify` | `Json` `{ matches }`: the document's hash from `documents().get`, looked up with `documents().verify` |
| GET | `/me` | `Json` `{ auth, key, org }` after `auth().whoami` (never the key's secret) |
| DELETE | `/documents/<id>` | 204 No Content |
| GET | `/errors/not-found` | Renders template `does-not-exist`; the crate's error handler answers `404` with the SDK error's `to_payload()`: `{ code: "TEMPLATE_NOT_FOUND", message, status: 404, requestId }` |

The five render routes (`/render/pdf`, `/render/preview`, `/render/stream`, `/render/file`, `/documents`) read optional query parameters `project`, `template` and `name`, defaulting to `getting-started`, `welcome` and `SDK Demo`; the SDK input is `{ project, template, data: { name } }`. An empty parameter keeps its default. `/render/pdf` and `/render/stream` name the download `<template>.pdf`; `/render/file` always writes `output/welcome.pdf`.

## Tests

`cargo test` runs the route tests (`src/tests.rs`) and the API contract's `impl` cases (`tests/contract.rs`), which mount these routes with the SDK pointed at a local mock server. The same suite checks the demo manifest against the contract's demo routes (with their groups and fields) and `static/poli-demo/` against the contract's demo kit, and runs `check-consumer.py docs` on the README and the docs site, with a script it downloads (it needs `curl`, `python3` and network access; the docs check also needs `git` and a full clone with the release tags). `cargo test` also fails when a Rust block of the crate README is no longer a copy of the app's region. The contract cases need `POLI_CONTRACT=<path to contract.json>`; without it `cargo test` fails (see the crate README, "Contract tests").
