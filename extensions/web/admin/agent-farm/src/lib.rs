//! Farm domain of the admin dashboard: read-only pages over the Dynapps
//! farm-api, for every signed-in person.
//!
//! The console holds no farm-api credential. Each request reads farm-api with
//! a token of the person looking: the identity token the gateway already signs
//! for the external MCP server farm-api trusts (`identity_server` in
//! `services/web/config/farm.yaml`, [`config`]), refused to someone not
//! entitled to that server. farm-api decides what the token reads: the owner
//! of a tenant all of it, a department lead their people (the lists ask for
//! `view=members`), anyone else their own and the shared agents they are in.
//! The list pages ask farm-api for `?tenant=*` (every tenant the token can
//! see); `?tenant=<slug>` narrows a page to one tenant. A detail page names
//! the row's own tenant. When no token can be had for the viewer or farm-api
//! fails, the page says so in the shell's "could not be loaded" notice; it
//! never answers 500.
//!
//! The pages: a dashboard that summarises and links the rest, Tenants (one row
//! each), Tasks (and one task), Agents (and one agent), Schedules, Credentials
//! (metadata only, never a value) and Cost. The pages used to live under
//! `/admin/agent-farm`; that path redirects to `/admin/farm`.
//!
//! What a task cost and what it said come from systemprompt, not from
//! farm-api: [`sp`] reads `ai_requests` and the conversation tables through
//! the admin read pool, keyed by the task's gateway session and Claude Code
//! session, and only for tasks farm-api returned to the viewer. Costs are
//! shown in USD, as systemprompt stores them.
//!
//! - [`config`] — `services/web/config/farm.yaml`.
//! - [`client`] — the farm-api HTTP client (GET only) and the viewer's token.
//! - [`people`] — the dashboard's tasks by person, and how far the viewer
//!   reads.
//! - [`models`] — the response shapes the pages read.
//! - [`views`] — the task page view models, pure.
//! - [`sp`] — systemprompt's record of each task's calls and conversation.
//! - [`usage`] — the view models of that record, pure.
//! - [`routes`] — the SSR routes the admin router merges.

pub mod agent_evals_section;
pub mod agent_page;
pub mod agent_route;
pub mod agents;
pub mod agents_detail;
pub mod agents_evals;
pub mod agents_stats;
pub mod agents_view;
pub mod agents_who;
pub mod attention;
pub mod attention_quality;
pub mod client;
pub mod config;
pub mod cost;
pub mod cost_range;
pub mod cost_report;
pub mod cost_tiles;
pub mod cost_view;
pub mod credentials;
pub mod credentials_view;
pub mod dashboard;
pub mod dashboard_tiles;
pub mod dashboard_view;
pub mod filters;
pub mod handlers;
pub mod handlers_task;
pub mod models;
pub mod models_agents;
pub mod models_evals;
pub mod models_lists;
pub mod people;
pub mod routes;
pub mod schedules;
pub mod schedules_view;
pub mod sp;
pub mod tasks_list;
pub mod tasks_row;
pub mod tasks_view;
pub mod tenants;
pub mod tenants_view;
pub mod types;
pub mod usage;
pub mod views;
pub mod views_task;
pub mod views_tenant;
pub mod window;
