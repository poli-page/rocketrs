// rocket::Error is large (~224 bytes) but #[rocket::main] dictates the
// return type, so the only fix would be a manual main() wrapper. Not
// worth it for an example app.
#![allow(clippy::result_large_err)]

//! Rocket example app for `poli-page-rocket`.
//!
//! Run with:
//! ```bash
//! POLI_PAGE_API_KEY=pp_sandbox_... cargo run --bin example-app
//! ```
//!
//! Or put the variables in a `.env` file in the directory you run it from
//! (it is gitignored) and `cargo run --bin example-app`: the file is read
//! before Rocket starts and fills in any variable the shell has not already
//! exported (the shell wins).

// region: tracing
use tracing_subscriber::EnvFilter;

/// `RUST_LOG` wins. Without it: `info`, and the integration's events from
/// `debug`.
fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,poli_page_rocket=debug".into()),
        )
        .init();
}
// endregion: tracing

#[rocket::main]
async fn main() -> Result<(), rocket::Error> {
    let _ = dotenvy::from_path(".env");

    init_tracing();

    poli_page_rocket_example_app::rocket()
        .launch()
        .await
        .map(|_| ())
}
