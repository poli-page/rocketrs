// region: render-pdf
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
// endregion: render-pdf

#[get("/render/preview?<params..>")]
pub async fn preview(
    params: DemoParams,
    client: &State<PoliPageClient>,
) -> Result<PreviewResponse, PoliPageError> {
    let result = client.render().preview(params.input()).await?;
    Ok(PreviewResponse::from(result))
}

// region: render-stream
#[get("/render/stream?<params..>")]
pub async fn stream(
    params: DemoParams,
    client: &State<PoliPageClient>,
) -> Result<PdfResponse, PoliPageError> {
    let input = params.input();
    let filename = format!("{}.pdf", input.template);
    let stream = client.render().pdf_stream(input).await?;
    Ok(PdfResponse::stream(stream).filename(filename).inline())
}
// endregion: render-stream

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderFileResult {
    path: String,
    size_bytes: u64,
}

/// Demo step 3: `poli_page::render_to_file` — stream the PDF straight to disk,
/// memory-bounded regardless of size.
#[post("/render/file?<params..>")]
pub async fn file(
    params: DemoParams,
    client: &State<PoliPageClient>,
) -> Result<Json<RenderFileResult>, PoliPageError> {
    let path = std::path::Path::new("output").join("welcome.pdf");

    poli_page::render_to_file(client.client(), params.input(), &path).await?;

    let size_bytes = tokio::fs::metadata(&path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);

    Ok(Json(RenderFileResult {
        path: path.to_string_lossy().into_owned(),
        size_bytes,
    }))
}
