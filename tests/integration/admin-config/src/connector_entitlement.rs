//! A connection's `entitled` takes the `mcp_server/<id>` access-control
//! decision the bridge manifest applies: a server the caller's roles or groups
//! are not admitted to is not entitled, not ready and not offered, whatever the
//! caller holds for it. The `connector` dimension is left out of that
//! decision, because its provider reads the same snapshot.

use std::sync::Arc;
use std::time::Duration;

use systemprompt::database::Database;
use systemprompt::governance::authz::{
    Access, AccessControlRepository, EntityKind, RuleType, UpsertRuleParams,
};
use systemprompt::identifiers::UserId;
use systemprompt::marketplace::{MarketplaceCandidate, MarketplaceFilter};
use systemprompt::models::bridge::manifest::ManagedMcpServer;
use systemprompt_web_admin_core::authz::connector::connector_rule_type;
use systemprompt_web_admin_core::connections::ConnectionSnapshot;
use systemprompt_web_admin_core::connections::readiness::NotReady;
use systemprompt_web_admin_core::connections::source::get_connections;
use systemprompt_web_admin_core::marketplace_filter::TemplateMarketplaceFilter;
use systemprompt_web_admin_identity::authz::group::group_rule_type;
use systemprompt_web_admin_platform::repositories::connectors::connector_accounts as accounts;

use crate::fixtures::{insert_user_with_roles, unique};
use crate::tempdb::TempDb;

const CRM: &str = "crm-mcp";
const RESOLVE_WITHIN: Duration = Duration::from_secs(20);

// One connector-backed external server: it requires the person's own grant.
fn fixture_services() -> systemprompt::manifest::services::ServicesView {
    let directory = tempfile::tempdir().expect("services fixture");
    let path = directory.path().join("config.yaml");
    std::fs::write(
        &path,
        "mcp_servers:\n\
         \x20 crm-mcp:\n\
         \x20   server_type: external\n\
         \x20   endpoint: https://crm.example.test/mcp\n\
         \x20   enabled: true\n\
         \x20   display_in_web: false\n\
         \x20   tool_policy: allow\n\
         \x20   oauth: {required: false, scopes: [user], audience: mcp, client_id: null}\n\
         \x20   connector: {adapter: generic, scopes: [tools:read]}\n",
    )
    .expect("write services fixture");
    dynapps_test_common::services_view(&path)
}

struct Harness {
    db: TempDb,
    services: systemprompt_web_admin_core::extension_services::ExtensionServices,
    filter: Arc<dyn MarketplaceFilter>,
    repo: AccessControlRepository,
}

impl Harness {
    async fn create_or_skip() -> Option<Self> {
        let db = TempDb::create().await?;
        let services = dynapps_test_common::extension_services(&db.pool, fixture_services());
        let database: systemprompt::database::DbPool = Arc::new(Database::from_pools(
            Arc::clone(&db.pool),
            Some(Arc::clone(&db.pool)),
        ));
        let filter = TemplateMarketplaceFilter::from_db(&database, services.clone());
        let repo = AccessControlRepository::from_pool(Arc::clone(&db.pool));
        repo.upsert_entity(EntityKind::McpServer, CRM, false, "code:test-fixture")
            .await
            .expect("register the server closed");
        Some(Self {
            db,
            services,
            filter,
            repo,
        })
    }

    // Opens the server to one subject value, as a `rules.yaml` allow does.
    async fn allow(&self, rule_type: RuleType, value: &str) {
        self.repo
            .upsert_rule(UpsertRuleParams {
                entity_type: EntityKind::McpServer,
                entity_id: CRM,
                rule_type,
                rule_value: value,
                access: Access::Allow,
                justification: None,
                source: "code:test-fixture",
            })
            .await
            .expect("upsert allow rule");
    }

    async fn user(&self, roles: &[&str], groups: &[&str]) -> UserId {
        let id = unique("entitled-user");
        let roles: Vec<String> = roles.iter().map(|r| (*r).to_owned()).collect();
        insert_user_with_roles(&self.db.pool, &id, &roles).await;
        for group in groups {
            sqlx::query(
                "INSERT INTO groups (id, name, source) VALUES ($1, $1, 'dashboard')
                 ON CONFLICT (id) DO NOTHING",
            )
            .bind(*group)
            .execute(&*self.db.pool)
            .await
            .expect("insert group");
            sqlx::query(
                "INSERT INTO group_members (group_id, user_id, source) VALUES ($1, $2, 'adfs')",
            )
            .bind(*group)
            .bind(&id)
            .execute(&*self.db.pool)
            .await
            .expect("record group membership");
        }
        UserId::new(id)
    }

    async fn record_verified(&self, user: &UserId) {
        let mut tx = self.db.pool.begin().await.expect("begin");
        let mut row = accounts::get_locked_account(&mut tx, user, CRM)
            .await
            .expect("lock account");
        row.status = "connected".into();
        row.auth_method = Some("oauth".into());
        row.verified_at = Some(chrono::Utc::now());
        accounts::update_account(&mut tx, user, &row)
            .await
            .expect("update account");
        tx.commit().await.expect("commit");
    }

    async fn snapshot(&self, user: &UserId) -> ConnectionSnapshot {
        tokio::time::timeout(
            RESOLVE_WITHIN,
            get_connections(&self.db.pool, &self.services, user),
        )
        .await
        .expect("the snapshot resolves without recursing")
        .expect("connections")
    }

    async fn entitled(&self, user: &UserId) -> bool {
        self.snapshot(user)
            .await
            .connections
            .into_iter()
            .find(|c| c.provider == CRM)
            .unwrap_or_else(|| panic!("{CRM} is in the full snapshot"))
            .entitled
    }

    async fn offered(&self, user: &UserId) -> bool {
        self.snapshot(user)
            .await
            .entitled_only()
            .connections
            .iter()
            .any(|c| c.provider == CRM)
    }

    async fn connector_band(&self, user: &UserId) -> Vec<String> {
        tokio::time::timeout(RESOLVE_WITHIN, self.services.subject_attributes(user))
            .await
            .expect("the connector band resolves without recursing")
            .expect("subject attributes")
            .values(&connector_rule_type())
            .to_vec()
    }

    async fn in_manifest(&self, user: &UserId) -> bool {
        let candidate = MarketplaceCandidate {
            managed_mcp_servers: vec![mcp_entry(CRM)],
            ..MarketplaceCandidate::default()
        };
        tokio::time::timeout(RESOLVE_WITHIN, self.filter.filter(user, candidate))
            .await
            .expect("the manifest filter resolves without recursing")
            .expect("filter")
            .managed_mcp_servers
            .iter()
            .any(|m| m.id.as_str() == CRM)
    }
}

fn mcp_entry(name: &str) -> ManagedMcpServer {
    serde_json::from_value(serde_json::json!({
        "name": name, "url": "https://example.test/mcp",
    }))
    .expect("mcp entry")
}

#[tokio::test]
async fn a_server_open_only_to_another_group_is_not_entitled_even_when_connected() {
    let Some(h) = Harness::create_or_skip().await else {
        return;
    };
    let demos = unique("demos");
    let elsewhere = unique("staff");
    h.allow(group_rule_type(), &demos).await;
    let staff = h.user(&["user"], &[elsewhere.as_str()]).await;
    h.record_verified(&staff).await;

    let connection = h
        .snapshot(&staff)
        .await
        .connections
        .into_iter()
        .find(|c| c.provider == CRM)
        .expect("listed in the full snapshot");
    assert!(!connection.entitled);
    assert_eq!(connection.readiness(), Err(NotReady::NotEntitled));
    assert!(
        !connection
            .actions
            .iter()
            .any(|a| a == "connect" || a == "reconnect"),
        "no OAuth is offered: {:?}",
        connection.actions
    );
    assert!(!h.offered(&staff).await, "the Connectors page omits it");
    assert!(!h.in_manifest(&staff).await);
    assert!(!h.connector_band(&staff).await.contains(&CRM.to_owned()));

    h.db.cleanup().await;
}

#[tokio::test]
async fn a_server_open_to_one_of_the_callers_groups_is_entitled() {
    let Some(h) = Harness::create_or_skip().await else {
        return;
    };
    let demos = unique("demos");
    let elsewhere = unique("staff");
    h.allow(group_rule_type(), &demos).await;
    let member = h
        .user(&["user"], &[elsewhere.as_str(), demos.as_str()])
        .await;

    assert!(h.entitled(&member).await);
    assert!(h.offered(&member).await);
    let connection = h
        .snapshot(&member)
        .await
        .connections
        .into_iter()
        .find(|c| c.provider == CRM)
        .expect("listed");
    assert_eq!(connection.actions, ["connect"]);

    h.record_verified(&member).await;
    assert!(h.in_manifest(&member).await);
    assert!(h.connector_band(&member).await.contains(&CRM.to_owned()));

    h.db.cleanup().await;
}

#[tokio::test]
async fn a_server_open_only_to_another_role_is_not_entitled() {
    let Some(h) = Harness::create_or_skip().await else {
        return;
    };
    h.allow(RuleType::ROLE, "platform_admin").await;
    let plain = h.user(&["user"], &[]).await;
    h.record_verified(&plain).await;

    assert!(!h.entitled(&plain).await);
    assert!(!h.offered(&plain).await);
    assert!(!h.in_manifest(&plain).await);

    h.db.cleanup().await;
}

#[tokio::test]
async fn a_server_open_to_the_callers_role_is_entitled() {
    let Some(h) = Harness::create_or_skip().await else {
        return;
    };
    h.allow(RuleType::ROLE, "platform_admin").await;
    let operator = h.user(&["user", "platform_admin"], &[]).await;

    assert!(h.entitled(&operator).await);
    assert!(h.offered(&operator).await);

    h.db.cleanup().await;
}

#[tokio::test]
async fn a_connector_rule_on_the_server_resolves_without_recursing_and_matches_no_one() {
    let Some(h) = Harness::create_or_skip().await else {
        return;
    };
    h.allow(connector_rule_type(), CRM).await;
    let user = h.user(&["user"], &[]).await;
    h.record_verified(&user).await;

    assert!(
        !h.entitled(&user).await,
        "the connector dimension is left out of entitlement, so its rule cannot admit"
    );
    assert!(!h.connector_band(&user).await.contains(&CRM.to_owned()));
    assert!(!h.in_manifest(&user).await);

    h.db.cleanup().await;
}
