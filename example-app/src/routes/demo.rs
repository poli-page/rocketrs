//! The demo explorer: `GET /` answers the shared Poli Page demo page
//! (`static/poli-demo/`, vendored and stamped) and `GET /demo-manifest.json`
//! the manifest it reads. The page lists the app's routes from the manifest,
//! each with the handler's own SDK call as its code (a test checks it).
//!
//! `include_str!` resolves at compile time so the binary is self-contained;
//! editing either file requires a rebuild. The rest of the kit (script,
//! styles, fonts) is served from `/poli-demo/` (see `lib.rs`).

use rocket::get;
use rocket::response::content::{RawHtml, RawJson};

const DEMO_HTML: &str = include_str!("../../static/poli-demo/index.html");
const MANIFEST_JSON: &str = include_str!("../../static/demo-manifest.json");

#[get("/")]
pub fn index() -> RawHtml<&'static str> {
    RawHtml(DEMO_HTML)
}

#[get("/demo-manifest.json")]
pub fn manifest() -> RawJson<&'static str> {
    RawJson(MANIFEST_JSON)
}
