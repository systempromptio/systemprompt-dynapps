//! Per-section assembly for the bridge profile payload.
//!
//! Each function owns one card on the profile pane: the usage reads (two
//! lanes, at most two connections), the usage view-model, the bridge gateway
//! block, and the agents block. Falls back to empty defaults on failure so a
//! missing section renders as an empty card rather than a page-level error.
//! Marketplaces resolve through the admin subject matrix, not the manifest
//! audience, so a per-user deny hides one that a group grants.

use std::sync::Arc;
use systemprompt::manifest::services::ResolvedCatalog;

use sqlx::PgPool;
use systemprompt::identifiers::{TenantId, UserId};
use systemprompt::manifest::Profile;

use systemprompt_web_admin_core::repositories::bridge::{BridgeIdentityRow, find_bridge_user};
use systemprompt_web_admin_core::repositories::user_usage as usage_repo;

use super::{AgentItem, AgentsBlock, BridgeProfileBlock, ProfileMarketplaceView, ProfileUsage};

pub(super) struct UsageSections {
    pub(super) d1: usage_repo::UsageWindow,
    pub(super) d7: usage_repo::UsageWindow,
    pub(super) d30: usage_repo::UsageWindow,
    pub(super) top_models: Vec<usage_repo::ModelShare>,
    pub(super) conversations: usage_repo::ConversationSummary,
    pub(super) bridge_user: Option<BridgeIdentityRow>,
}

// Why: one profile visit used to hold six pool connections at once (one per
// card), so a few people opening the pane starved every other page. The reads
// run in two lanes, each one after the other: at most two connections.
pub(super) async fn load_usage_sections(pool: &Arc<PgPool>, user_id: &UserId) -> UsageSections {
    let windows = async {
        let mut windows = [usage_repo::UsageWindow::default(); 3];
        for (window, days) in windows.iter_mut().zip([1, 7, 30]) {
            *window = usage_repo::get_usage_window(pool, user_id, days)
                .await
                .inspect_err(
                    |e| tracing::warn!(error = %e, days, "bridge profile: usage window failed"),
                )
                .unwrap_or_default();
        }
        windows
    };
    let rest = async {
        let top_models = usage_repo::list_top_models(
            pool,
            user_id,
            Some(usage_repo::CONVERSATION_WINDOW_DAYS),
            5,
        )
        .await
        .inspect_err(|e| tracing::warn!(error = %e, "bridge profile: top skills failed"))
        .unwrap_or_default();
        let conversations = usage_repo::get_conversation_summary(pool, user_id)
            .await
            .inspect_err(
                |e| tracing::warn!(error = %e, "bridge profile: conversation summary failed"),
            )
            .unwrap_or_default();
        let bridge_user = find_bridge_user(pool, user_id)
            .await
            .inspect_err(|e| {
                tracing::warn!(error = %e, user_id = %user_id, "bridge_profile: find_bridge_user failed");
            })
            .ok()
            .flatten();
        (top_models, conversations, bridge_user)
    };
    let ([d1, d7, d30], (top_models, conversations, bridge_user)) = tokio::join!(windows, rest);

    UsageSections {
        d1,
        d7,
        d30,
        top_models,
        conversations,
        bridge_user,
    }
}

pub(super) fn build_usage(sections: UsageSections) -> ProfileUsage {
    ProfileUsage {
        d1: sections.d1,
        d7: sections.d7,
        d30: sections.d30,
        top_models: sections.top_models,
        conversations: sections.conversations,
    }
}

pub(super) fn read_tenant_id(profile: &Profile) -> Option<TenantId> {
    profile
        .cloud
        .as_ref()
        .and_then(|cloud| cloud.tenant_id.clone())
}

pub(super) fn build_bridge_profile_block(
    services: &systemprompt_web_admin_core::extension_services::ExtensionServices,
    boot: &systemprompt_web_admin_core::extension_boot::ExtensionBoot,
    catalog: &ResolvedCatalog,
) -> Option<BridgeProfileBlock> {
    let profile = boot.profile();
    let config = services.config();
    let gateway = config.gateway_config().filter(|g| g.enabled)?;

    let base = boot.config().api_external_url.trim_end_matches('/');
    let prefix = gateway.inference_path_prefix.trim_end_matches('/');
    let inference_gateway_base_url = format!("{base}{prefix}");

    let models: Vec<String> = catalog
        .advertised_models(None)
        .filter(|model| catalog.enabled_hops(model.id.as_str()).next().is_some())
        .map(|model| model.id.as_str().to_owned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    let organization_uuid = profile
        .cloud
        .as_ref()
        .and_then(|cloud| cloud.tenant_id.as_ref())
        .map(TenantId::organization_uuid);

    let models_count = models.len();
    Some(BridgeProfileBlock {
        inference_gateway_base_url,
        auth_scheme: gateway.auth_scheme.clone(),
        models,
        models_count,
        organization_uuid,
    })
}

pub(super) fn build_agents_block(
    boot: &systemprompt_web_admin_core::extension_boot::ExtensionBoot,
) -> AgentsBlock {
    let services_path = boot.baked_services_root();

    let agents = match systemprompt_web_admin_core::catalog_index::agents::list_configured_agents(
        &services_path,
    ) {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!(error = %e, "list_configured_agents failed for profile pane");
            return AgentsBlock::default();
        },
    };

    let visible: Vec<_> = agents.into_iter().filter(|a| a.show_in_ui).collect();
    let total = visible.len() as i64;
    let enabled = visible.iter().filter(|a| a.enabled).count() as i64;

    let items = visible
        .into_iter()
        .map(|a| AgentItem {
            id: a.id.as_str().to_owned(),
            display_name: if a.name.is_empty() {
                a.id.as_str().to_owned()
            } else {
                a.name
            },
            enabled: a.enabled,
        })
        .collect();

    AgentsBlock {
        total,
        enabled,
        items,
    }
}

pub(super) async fn build_reachable_marketplaces(
    services: &systemprompt_web_admin_core::extension_services::ExtensionServices,
    boot: &systemprompt_web_admin_core::extension_boot::ExtensionBoot,
    pool: &PgPool,
    user_id: &UserId,
    roles: Vec<String>,
) -> systemprompt_web_admin_core::error::AdminResult<Vec<ProfileMarketplaceView>> {
    let services_path = systemprompt_web_admin_core::request::get_services_path(boot);
    let manifests =
        systemprompt_web_admin_core::catalog_index::manifests::list_marketplace_configs(
            &services_path,
        )
        .inspect_err(|e| tracing::warn!(error = %e, "bridge profile: marketplace configs failed"))
        .unwrap_or_default();
    if manifests.is_empty() {
        return Ok(Vec::new());
    }
    let rows = manifests
        .iter()
        .map(|m| (m.id.as_str().to_owned(), m.name.clone(), None))
        .collect();
    let sections = vec![("marketplace".to_owned(), "Marketplaces".to_owned(), rows)];

    let subject = systemprompt_web_admin_core::repositories::entitlement::user_subject(
        services, user_id, roles,
    )
    .await?;
    let resolved = systemprompt_web_admin_core::repositories::entitlement::resolve_subject_matrix(
        pool, services, &subject, sections,
    )
    .await?;

    let Some(section) = resolved.into_iter().next() else {
        return Ok(Vec::new());
    };
    Ok(section
        .rows
        .into_iter()
        .filter(|row| row.effective == "allow")
        .filter_map(|row| {
            let manifest = manifests.iter().find(|m| m.id.as_str() == row.entity_id)?;
            Some(ProfileMarketplaceView {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                version: manifest.version.clone(),
                plugin_count: manifest.plugins.len(),
                layer: row.source.layer,
            })
        })
        .collect())
}
