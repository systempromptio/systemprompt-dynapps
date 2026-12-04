//! Broker-only accessor that signs the caller's identity for one external
//! server.

use super::{live_user, require_broker};
use crate::services::identity_token;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::http::header::CACHE_CONTROL;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use sqlx::PgPool;
use std::sync::Arc;
use systemprompt_web_admin_core::error::{AdminError, AdminResult};
use systemprompt_web_admin_core::extension_boot::ExtensionBoot;

pub(crate) async fn token(
    Extension(services): Extension<
        systemprompt_web_admin_core::extension_services::ExtensionServices,
    >,
    State(pool): State<Arc<PgPool>>,
    Extension(boot): Extension<ExtensionBoot>,
    Path(server): Path<String>,
    headers: HeaderMap,
) -> AdminResult<Response> {
    require_broker(boot.secrets().as_ref(), &headers)?;
    let user = live_user(&pool, &boot, &headers, false).await?;
    let issuer = identity_token::Issuer {
        services: &services,
        authority: boot.token_authority().as_ref(),
        iss: &boot.config().jwt_issuer,
        server: &server,
    };
    let session = user
        .session_id
        .as_ref()
        .ok_or_else(|| AdminError::Unauthorized("A live login session is required".into()))?;
    let access_token =
        identity_token::issue(&pool, issuer, &user.user_id, session.as_str()).await?;
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({"access_token": access_token})),
    )
        .into_response())
}
