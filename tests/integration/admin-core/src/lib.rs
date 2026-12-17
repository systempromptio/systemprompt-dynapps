//! Integration coverage for the admin crates' repositories against a
//! live Postgres: user identity and provisioning, the project split, the
//! analytics read models, the dashboard counters, the
//! governance record, and the trace explorer.
//!
//! Every test runs against its OWN throwaway database created on the server
//! named by `DATABASE_URL`, with the real extension schema installed, so the
//! shared application tables are never read, written, or truncated. The
//! database is dropped on completion, and each test self-skips when no test
//! database URL is configured.
//!
//! Installing the real schema also runs the web extension's seeds, so the
//! suite asserts on rows it inserted and on deltas rather than on a table
//! being empty; `fixtures` documents the baseline.

#[cfg(test)]
mod analysis_report_digest;
#[cfg(test)]
mod analytics_billing_source;
#[cfg(test)]
mod analytics_content_metrics;
#[cfg(test)]
mod analytics_content_rollup;
#[cfg(test)]
mod analytics_context_detail;
#[cfg(test)]
mod analytics_context_messages;
#[cfg(test)]
mod analytics_contexts;
#[cfg(test)]
mod analytics_request_stats;
#[cfg(test)]
mod analytics_requests;
#[cfg(test)]
mod analytics_session_children;
#[cfg(test)]
mod analytics_session_detail;
#[cfg(test)]
mod analytics_site;
#[cfg(test)]
mod approvals;
#[cfg(test)]
mod audit_chain_seal;
#[cfg(test)]
mod conversation_facts_attach;
#[cfg(test)]
mod conversation_facts_detail;
#[cfg(test)]
mod conversation_facts_list;
#[cfg(test)]
mod conversation_native_sessions;
#[cfg(test)]
mod conversation_rows_facts;
#[cfg(test)]
#[cfg(test)]
mod dashboard_counters;
#[cfg(test)]
mod dashboard_entity_links;
#[cfg(test)]
#[cfg(test)]
mod dashboard_session_summary;
#[cfg(test)]
mod dashboard_session_updates;
#[cfg(test)]
mod dashboard_sessions;
#[cfg(test)]
mod dashboard_traffic_content;
#[cfg(test)]
mod dashboard_traffic_geo;
#[cfg(test)]
mod dashboard_traffic_queries;
#[cfg(test)]
mod dashboard_usage_daily;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod gateway_policy_warn_mode;
#[cfg(test)]
mod governance_counts;
#[cfg(test)]
mod governance_decision_calls;
#[cfg(test)]
mod governance_facets;
#[cfg(test)]
mod governance_warn_mode;
#[cfg(test)]
mod history_managed_members;
#[cfg(test)]
mod history_unified;
#[cfg(test)]
mod mcp_servers_yaml;
#[cfg(test)]
mod personal_provider_keys;
#[cfg(test)]
mod req_026_audit_completeness;
#[cfg(test)]
mod req_044_access_matrix;
#[cfg(test)]
mod request_scopes;
#[cfg(test)]
mod request_scopes_core;
#[cfg(test)]
mod roster_last_seen;
#[cfg(test)]
mod scope_attribution;
#[cfg(test)]
mod service_accounts;
#[cfg(test)]
mod tempdb;
#[cfg(test)]
mod tool_activity_intent_rows;
#[cfg(test)]
mod traces_list;
#[cfg(test)]
mod traces_spans;
#[cfg(test)]
mod traces_spans_resolve;
#[cfg(test)]
mod traces_stats;
#[cfg(test)]
mod usage_conversation_summary;
#[cfg(test)]
mod usage_metrics;
#[cfg(test)]
mod usage_reconciliation;
#[cfg(test)]
mod users_access_matrix;
#[cfg(test)]
mod users_access_matrix_dimensions;
#[cfg(test)]
mod users_access_rules;
#[cfg(test)]
mod users_activity_record;
#[cfg(test)]
mod users_ai_request_summary;

#[cfg(test)]
mod access_expiry;
#[cfg(test)]
mod authz_cost_centre_provider;
#[cfg(test)]
mod authz_group_provider;
#[cfg(test)]
mod authz_practice_provider;
#[cfg(test)]
mod authz_project_provider;
#[cfg(test)]
mod groups_crud;
#[cfg(test)]
mod groups_mappings;
#[cfg(test)]
mod groups_marketplaces;
#[cfg(test)]
mod groups_members;
#[cfg(test)]
mod groups_usage;
#[cfg(test)]
mod member_subscriptions;
#[cfg(test)]
mod notifications_group_audience;
#[cfg(test)]
mod projects_crud;
#[cfg(test)]
mod projects_members;
#[cfg(test)]
mod users_federated_sso;
#[cfg(test)]
mod users_identity;
#[cfg(test)]
mod users_identity_envelope;
#[cfg(test)]
mod users_lookups;
#[cfg(test)]
mod users_manual_roles;
#[cfg(test)]
mod users_revocation;
#[cfg(test)]
mod users_scope;
#[cfg(test)]
mod users_timed_role;

#[cfg(test)]
mod dashboard_query_scaling;

#[cfg(test)]
mod gateway_accounting_recovery;

#[cfg(test)]
mod gateway_owner_isolation;

#[cfg(test)]
#[cfg(test)]
mod managed_revisions;

#[cfg(test)]
mod data_console;

#[cfg(test)]
mod sync_plane_restart_stability;

#[cfg(test)]
mod sso_harness;

#[cfg(test)]
mod sso_oidc_flow;

#[cfg(test)]
mod sso_oidc_refusals;

#[cfg(test)]
mod sso_oidc_correlation;

#[cfg(test)]
mod sso_state_store;

#[cfg(test)]
mod sso_account_linking;

#[cfg(test)]
mod sso_password_account;
