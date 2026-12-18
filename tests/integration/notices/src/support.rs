//! The chain a notice takes in production, over a throwaway database: the
//! gate's router with the real outbox sink, and core's real notification
//! pipeline with the declared-subjects provider as its only one.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chrono::Utc;
use dynapps_notices::gate::Ceiling;
use dynapps_notices::{
    DeclaredSubjects, NoticesConfig, NoticesState, SystemClock, extension_router,
};
use ring::signature::Ed25519KeyPair;
use serde_json::{Value, json};
use sqlx::PgPool;
use systemprompt::database::{Database, DbPool};
use systemprompt::events::process_origin;
use systemprompt::events::services::durable::DurableOutbox;
use systemprompt::extension::notifications::{DynNotificationSink, ResourceVisibility};
use systemprompt::identifiers::{EventOutboxId, InstanceId, UserId};
use systemprompt::manifest::profile::NotificationsProfile;
use systemprompt::models::notifications::NotificationEvent;
use systemprompt::notifications::sink::OutboxNotificationSink;
use systemprompt::notifications::{
    BatchContext, DefaultRouter, NotificationPipeline, NotificationRepositories, PipelineParts,
    ProcessOutcome,
};
use systemprompt::users::UserRepository;
use tower::ServiceExt as _;

pub(crate) const DECLARATION: &str = include_str!("../fixtures/farm.yaml");
pub(crate) const OWNER_EMAIL: &str = "ana@notices.test";
pub(crate) const RUN: &str = "AT-000042";
pub(crate) const ROUTINE: &str = "sch-7";

pub(crate) fn declaration() -> NoticesConfig {
    NoticesConfig::parse(DECLARATION).expect("the declaration loads")
}

pub(crate) fn db_pool(pool: &Arc<PgPool>) -> DbPool {
    Arc::new(Database::from_pools(
        Arc::clone(pool),
        Some(Arc::clone(pool)),
    ))
}

pub(crate) async fn seed_user(pool: &PgPool, id: &str, email: &str) -> UserId {
    sqlx::query("INSERT INTO users (id, name, email) VALUES ($1, $1, $2)")
        .bind(id)
        .bind(email)
        .execute(pool)
        .await
        .expect("seed a user");
    UserId::new(id.to_owned())
}

// The gate as core mounts it: `POST /{source}` under /api/hooks.
pub(crate) fn gate(pool: &Arc<PgPool>, owner: &UserId) -> Router {
    let db = db_pool(pool);
    let outbox = DurableOutbox::new(
        (**pool).clone(),
        process_origin(&InstanceId::new("notices-integration")),
    );
    let sink: DynNotificationSink = Arc::new(OutboxNotificationSink::new(Arc::new(outbox)));
    extension_router(NoticesState {
        config: Arc::new(declaration()),
        secrets: dynapps_test_common::fixture_secret_store(),
        users: Arc::new(UserRepository::new(&db)),
        pool: Arc::clone(pool),
        notifications: sink,
        publisher: None,
        ceiling: Arc::new(Ceiling::default()),
        clock: Arc::new(SystemClock),
        system_owner: owner.clone(),
    })
}

// A final notice of a failed task, as the farm's `json` format sends it.
pub(crate) fn failed_body() -> Value {
    json!({
        "task_id": RUN,
        "event": "final",
        "state": "failed",
        "failure_reason": "agent_error",
        "owner_email": OWNER_EMAIL,
        "name": "Nightly review",
        "schedule_id": ROUTINE,
    })
}

// The farm signs `<timestamp>.<raw body>` with the key the fixture declares.
pub(crate) async fn deliver(gate: &Router, body: &Value) -> StatusCode {
    let raw = serde_json::to_vec(body).expect("a body serialises");
    let stamp = Utc::now().timestamp().to_string();
    let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).expect("a seed makes a key");
    let mut signed = stamp.as_bytes().to_vec();
    signed.push(b'.');
    signed.extend_from_slice(&raw);
    let signature = STANDARD.encode(key.sign(&signed).as_ref());
    let request = Request::builder()
        .method("POST")
        .uri("/farm")
        .header("content-type", "application/json")
        .header("X-Agent-Farm-Signature-Ed25519", signature)
        .header("X-Agent-Farm-Timestamp", stamp)
        .body(Body::from(raw))
        .expect("a request");
    gate.clone()
        .oneshot(request)
        .await
        .expect("the gate answers")
        .status()
}

// The fact the sink appended for the notifications consumer, as the consumer
// reads it.
pub(crate) async fn appended(pool: &PgPool) -> (EventOutboxId, NotificationEvent) {
    let row: (String, Value) = sqlx::query_as(
        "SELECT id, fact->'data' FROM event_outbox
         WHERE consumer = 'notifications' ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("the gate appended a fact");
    let event = serde_json::from_value(row.1).expect("the fact carries a notification event");
    (EventOutboxId::new(row.0), event)
}

pub(crate) fn provider(pool: &Arc<PgPool>) -> Arc<dyn ResourceVisibility> {
    Arc::new(DeclaredSubjects::new(
        &declaration(),
        Some(Arc::clone(pool)),
    ))
}

// Core's pipeline, with the seams a deployment gives it for these notices: the
// default router (a notice names its person directly) and this extension's
// provider for the kinds the declaration names.
pub(crate) async fn route(
    pool: &Arc<PgPool>,
    outbox_id: &EventOutboxId,
    event: &NotificationEvent,
) -> ProcessOutcome {
    let db = db_pool(pool);
    let pipeline = NotificationPipeline::new(PipelineParts {
        routers: vec![Arc::new(DefaultRouter)],
        audiences: Vec::new(),
        visibilities: vec![provider(pool)],
        channels: Vec::new(),
        repos: Arc::new(NotificationRepositories::new(&db)),
        profile: NotificationsProfile::default(),
    });
    let mut conn = pool.acquire().await.expect("a connection");
    let mut ctx = BatchContext::load(&mut conn)
        .await
        .expect("the batch context");
    pipeline
        .process(outbox_id, event, &mut conn, &mut ctx)
        .await
        .expect("the pipeline processes the fact")
}

pub(crate) async fn inbox_of(pool: &PgPool, user: &UserId) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT kind, title, body FROM notifications
         WHERE recipient_user_id = $1 ORDER BY created_at",
    )
    .bind(user.as_str())
    .fetch_all(pool)
    .await
    .expect("read the inbox")
}

pub(crate) async fn withheld_reasons(pool: &PgPool, outbox_id: &EventOutboxId) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT reason FROM notification_delivery_failures
         WHERE outbox_id = $1 AND stage = 'visibility' ORDER BY at",
    )
    .bind(outbox_id.as_str())
    .fetch_all(pool)
    .await
    .expect("read the delivery failures")
}
