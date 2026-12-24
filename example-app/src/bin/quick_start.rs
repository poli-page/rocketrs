//! The README's and the docs' quick start: one route, pasteable into a new crate.
//!
//! Run with:
//! ```bash
//! POLI_PAGE_API_KEY=pp_sandbox_... cargo run --bin quick_start
//! ```

// region: quick-start
use poli_page::RenderInput;
use poli_page_rocket::{PdfResponse, PoliPageClient, PoliPageError, PoliPageFairing};
use rocket::{get, State};
use serde_json::json;

#[get("/render/pdf")]
async fn pdf(client: &State<PoliPageClient>) -> Result<PdfResponse, PoliPageError> {
    let input = RenderInput {
        project: "getting-started".into(),
        template: "welcome".into(),
        data: json!({ "name": "SDK Demo" }),
        ..Default::default()
    };
    let bytes = client.render().pdf(input).await?;
    Ok(PdfResponse::bytes(bytes).filename("welcome.pdf").inline())
}

#[rocket::launch]
fn rocket() -> _ {
    rocket::build()
        .attach(PoliPageFairing::from_env())
        .mount("/", rocket::routes![pdf])
}
// endregion: quick-start
