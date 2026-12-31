use poli_page::{ThumbnailFormat, ThumbnailOptions};
use poli_page_rocket::{
    DocumentRedirect, PoliPage, PoliPageClient, PoliPageError, PreviewResponse,
};
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::{delete, get, post, State};
use serde_json::{json, Value};
use std::num::IntErrorKind;

use super::render::DemoParams;

#[post("/documents?<params..>")]
pub async fn create(
    params: DemoParams,
    client: &State<PoliPageClient>,
) -> Result<Json<Value>, PoliPageError> {
    let descriptor = client.render().document(params.input()).await?;
    // The descriptor is Deserialize-only in the SDK; map by hand.
    Ok(Json(json!({
        // `id` is the key the demo explorer reads to unlock the stored-document calls.
        "id": descriptor.document_id,
        "documentId": descriptor.document_id,
        "organizationId": descriptor.organization_id,
        "projectId": descriptor.project_id,
        "projectSlug": descriptor.project_slug,
        "templateId": descriptor.template_id,
        "templateSlug": descriptor.template_slug,
        "environment": descriptor.environment,
        "apiKeyId": descriptor.api_key_id,
        "format": descriptor.format,
        "orientation": descriptor.orientation,
        "locale": descriptor.locale,
        "pageCount": descriptor.page_count,
        "sizeBytes": descriptor.size_bytes,
        "sha256": descriptor.sha256,
        "createdAt": descriptor.created_at,
        "metadata": descriptor.metadata,
        "presignedPdfUrl": descriptor.presigned_pdf_url,
        "expiresAt": descriptor.expires_at,
        "deleteAfter": descriptor.delete_after,
        "storage": descriptor.storage,
        "diagnostics": descriptor.diagnostics,
    })))
}

// region: get
#[get("/documents/<id>")]
pub async fn get(
    id: &str,
    client: &State<PoliPageClient>,
) -> Result<DocumentRedirect, PoliPageError> {
    let descriptor = client.documents().get(id).await?;
    Ok(DocumentRedirect::from(&descriptor))
}
// endregion: get

// region: delete
#[delete("/documents/<id>")]
pub async fn delete(id: &str, sdk: PoliPage<'_>) -> Result<Status, PoliPageError> {
    sdk.0.documents.delete(id).await?;
    Ok(Status::NoContent)
}
// endregion: delete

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
    short_side: Option<&str>,
    format: Option<&str>,
) -> Result<ThumbnailOptions, PoliPageError> {
    let out_of_range = || {
        bad_request(format!(
            "shortSide must be an integer from 0 to {}",
            u32::MAX
        ))
    };
    let short_side = short_side
        .map(|short_side| match short_side.parse::<i64>() {
            Ok(short_side) => u32::try_from(short_side).map_err(|_| out_of_range()),
            // An integer too large for `i64` is still an integer.
            Err(e)
                if matches!(
                    e.kind(),
                    IntErrorKind::PosOverflow | IntErrorKind::NegOverflow
                ) =>
            {
                Err(out_of_range())
            }
            Err(_) => Err(bad_request("shortSide must be an integer".to_owned())),
        })
        .transpose()?;
    let format = match format {
        None => None,
        Some("png") => Some(ThumbnailFormat::Png),
        Some("jpeg") => Some(ThumbnailFormat::Jpeg),
        Some("webp") => Some(ThumbnailFormat::Webp),
        Some(_) => return Err(bad_request("format must be png, jpeg or webp".to_owned())),
    };
    Ok(ThumbnailOptions {
        short_side,
        format,
        ..ThumbnailOptions::new()
    })
}

#[get("/documents/<id>/thumbnails?<shortSide>&<format>")]
#[allow(non_snake_case)] // the query parameter's name
pub async fn thumbnails(
    id: &str,
    shortSide: Option<&str>,
    format: Option<&str>,
    client: &State<PoliPageClient>,
) -> Result<Json<Value>, PoliPageError> {
    let options = thumbnail_options(shortSide, format)?;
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

// region: preview
#[get("/documents/<id>/preview")]
pub async fn preview(
    id: &str,
    client: &State<PoliPageClient>,
) -> Result<PreviewResponse, PoliPageError> {
    let result = client.documents().preview(id).await?;
    Ok(PreviewResponse::from(result))
}
// endregion: preview

#[get("/documents/<id>/proof")]
pub async fn proof(id: &str, client: &State<PoliPageClient>) -> Result<Json<Value>, PoliPageError> {
    let result = client.documents().proof(id).await?;
    let (proof, document, hashes) = (&result.proof, &result.proof.document, &result.proof.hashes);
    // The proof types are Deserialize-only in the SDK; map by hand.
    Ok(Json(json!({
        "jws": result.jws,
        "proof": {
            "iss": proof.iss,
            "iat": proof.iat,
            "type": proof.proof_type,
            "version": proof.version,
            "engineVersion": proof.engine_version,
            "document": {
                "id": document.id,
                "organizationId": document.organization_id,
                "projectId": document.project_id,
                "projectSlug": document.project_slug,
                "templateSlug": document.template_slug,
                "environment": document.environment,
                "createdAt": document.created_at,
                "pageCount": document.page_count,
                "sizeBytes": document.size_bytes,
                "format": document.format,
                "state": document.state,
            },
            "hashes": {
                "pdfSha256": hashes.pdf_sha256,
                "dataSha256": hashes.data_sha256,
                "bundleHash": hashes.bundle_hash,
            },
        },
    })))
}

/// Looks the stored PDF's SHA-256 up among the organization's documents: the
/// descriptor gives the hash, `documents().verify` finds its matches.
#[get("/documents/<id>/verify")]
pub async fn verify(
    id: &str,
    client: &State<PoliPageClient>,
) -> Result<Json<Value>, PoliPageError> {
    let descriptor = client.documents().get(id).await?;
    let Some(sha256) = descriptor.sha256 else {
        // No hash to look up: answer 404 PROOF_NOT_AVAILABLE here, without a
        // verify call (`verify_without_a_recorded_hash_answers_404_...` in tests.rs).
        return Err(PoliPageError(poli_page::Error::NotFound {
            status: 404,
            code: "PROOF_NOT_AVAILABLE".into(),
            message: "no hash was recorded for this document".into(),
            request_id: None,
            source: None,
        }));
    };
    let result = client.documents().verify(&sha256).await?;
    let matches: Vec<_> = result
        .matches
        .iter()
        .map(|m| {
            json!({
                "documentId": m.document_id,
                "projectSlug": m.project_slug,
                "templateSlug": m.template_slug,
                "environment": m.environment,
                "createdAt": m.created_at,
                "state": m.state,
            })
        })
        .collect();
    Ok(Json(json!({ "matches": matches })))
}
