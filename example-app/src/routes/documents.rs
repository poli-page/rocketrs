use poli_page::{ThumbnailFormat, ThumbnailOptions};
use poli_page_rocket::{DocumentRedirect, PoliPageClient, PoliPageError, PreviewResponse};
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::{delete, get, post, State};
use serde_json::{json, Value};

use super::render::DemoParams;

#[post("/documents?<params..>")]
pub async fn create(
    params: DemoParams,
    client: &State<PoliPageClient>,
) -> Result<Json<Value>, PoliPageError> {
    let descriptor = client.render().document(params.input()).await?;
    Ok(Json(json!({
        // `id` is the key the demo explorer reads to unlock the stored-document calls.
        "id": descriptor.document_id,
        "documentId": descriptor.document_id,
        "pageCount": descriptor.page_count,
        "sizeBytes": descriptor.size_bytes,
    })))
}

#[get("/documents/<id>")]
pub async fn get(
    id: &str,
    client: &State<PoliPageClient>,
) -> Result<DocumentRedirect, PoliPageError> {
    let descriptor = client.documents().get(id).await?;
    Ok(DocumentRedirect::to(&descriptor.presigned_pdf_url))
}

#[delete("/documents/<id>")]
pub async fn delete(id: &str, client: &State<PoliPageClient>) -> Result<Status, PoliPageError> {
    client.documents().delete(id).await?;
    Ok(Status::NoContent)
}

/// Smallest and largest `width` the thumbnails route accepts.
const WIDTH_RANGE: std::ops::RangeInclusive<u32> = 64..=1200;
/// Width used when the query has none.
const DEFAULT_WIDTH: u32 = 200;

/// A `400 VALIDATION_ERROR` through the crate's error handler, same as the
/// API's own validation errors.
fn bad_request(message: String) -> PoliPageError {
    PoliPageError(poli_page::Error::BadRequest {
        status: 400,
        code: "VALIDATION_ERROR".into(),
        message,
        request_id: None,
        source: None,
    })
}

fn thumbnail_options(
    width: Option<&str>,
    format: Option<&str>,
) -> Result<ThumbnailOptions, PoliPageError> {
    let width = match width {
        None => DEFAULT_WIDTH,
        Some(w) => w
            .parse::<u32>()
            .ok()
            .filter(|w| WIDTH_RANGE.contains(w))
            .ok_or_else(|| {
                bad_request(format!(
                    "width must be an integer from {} to {}",
                    WIDTH_RANGE.start(),
                    WIDTH_RANGE.end()
                ))
            })?,
    };
    let format = match format {
        None => None,
        Some("png") => Some(ThumbnailFormat::Png),
        Some("jpeg") => Some(ThumbnailFormat::Jpeg),
        Some("webp") => Some(ThumbnailFormat::Webp),
        Some(_) => return Err(bad_request("format must be png, jpeg or webp".to_owned())),
    };
    Ok(ThumbnailOptions {
        format,
        ..ThumbnailOptions::new().width(width)
    })
}

#[get("/documents/<id>/thumbnails?<width>&<format>")]
pub async fn thumbnails(
    id: &str,
    width: Option<&str>,
    format: Option<&str>,
    client: &State<PoliPageClient>,
) -> Result<Json<Value>, PoliPageError> {
    let options = thumbnail_options(width, format)?;
    let result = client.documents().thumbnails(id, Some(options)).await?;
    // Thumbnail is Deserialize-only in the SDK; map by hand.
    let value = json!(result
        .into_iter()
        .map(|t| json!({
            "page": t.page,
            "width": t.width,
            "height": t.height,
            "contentType": t.content_type,
            "data": t.data,
        }))
        .collect::<Vec<_>>());
    Ok(Json(value))
}

#[get("/documents/<id>/preview")]
pub async fn preview(
    id: &str,
    client: &State<PoliPageClient>,
) -> Result<PreviewResponse, PoliPageError> {
    let result = client.documents().preview(id).await?;
    Ok(PreviewResponse::from(result))
}
