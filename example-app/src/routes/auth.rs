use poli_page_rocket::{PoliPageClient, PoliPageError};
use rocket::get;
use rocket::serde::json::Json;
use rocket::State;
use serde_json::{json, Value};

#[get("/me")]
pub async fn whoami(client: &State<PoliPageClient>) -> Result<Json<Value>, PoliPageError> {
    let me = client.client().auth.whoami().await?;
    // WhoAmI is Deserialize-only in the SDK; map by hand. The API key's
    // secret is never part of it.
    Ok(Json(json!({
        "auth": {
            "mode": me.auth.mode,
            "keyType": me.auth.key_type,
            "environment": me.auth.environment,
            "role": me.auth.role,
            "expiresAt": me.auth.expires_at,
            "projects": me.auth.projects,
            "serviceAccount": me.auth.service_account.map(|s| json!({ "id": s.id, "name": s.name })),
        },
        "key": me.key.map(|k| json!({
            "id": k.id,
            "name": k.name,
            "prefix": k.prefix,
            "preview": k.preview,
            "createdAt": k.created_at,
            "lastUsedAt": k.last_used_at,
        })),
        "org": me.org.map(|o| json!({
            "id": o.id,
            "slug": o.slug,
            "name": o.name,
            "tier": o.tier,
            "lifecycleStatus": o.lifecycle_status,
        })),
    })))
}
