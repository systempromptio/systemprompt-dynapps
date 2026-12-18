# Changelog

All notable changes to this repository are recorded here, newest first.

Conventions (strict — hold every entry to them):

- Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/): an `## Unreleased`
  section at the top, then one `## <version> — <YYYY-MM-DD>` section per release, each with
  only the categories it needs, in this order: `### Breaking`, `### Added`, `### Changed`,
  `### Fixed`, `### Fixed

- **The authz hook loads a caller's subject once for all the models one `GET /v1/bridge/profile` asks about** (production, 2026-12-16: p50 3.7 s, p95 7.0 s over 711 calls in 8 h). Core 0.89 already probes the advertised models at most eight at a time and in order (`ModelAdmission::retain`), but each probe reached `authz_eval::read_subject`, and when the 30-second authorization caches were cold — the common case for a profile that DynWork asks for every few minutes — the eight concurrent probes each loaded the same subject attributes, active roles, parent chains and often the same entity rules. `AuthzCaches` (`extensions/web/shared/admin-core/src/authz/caches.rs`) now carries single-flight loads (`entity_grant_loads`, `parent_chain_loads`, `subject_loads`, built on the new `systemprompt_web_admin_core::single_flight::SingleFlight`): concurrent misses for one key share one load, and nothing is kept once it has answered, so how fresh a decision is stays the caches' own (`AUTHZ_TTL`, generation). Each key starts with `AuthzCaches::epoch`, so a caller arriving after an access-control change never joins a load that began before it; a failed load answers a deny to every caller sharing it, as each would have alone. Decisions are unchanged and every model is still decided on its own. Not measured in production (no HTTP load can be run there); the change removes up to seven of eight identical cold loads per profile. Code: `extensions/web/admin/governance/src/authz_eval/mod.rs`; test `tests/unit/web/src/single_flight.rs`.

- **The profile (`/admin/profile`, the home page for non-admins) reads its conversation card from `conversation_facts` and holds at most two pool connections** (production, 2026-12-16). `load_usage_sections` ran six queries at once, one pool connection each per visit, and the conversation card's recent list called `conversation_metrics_for` over every context the user ever had, then `conversation_title` per row (re-aggregating `conversation_requests` and parsing the first message), while its totals and by-model split each re-aggregated `conversation_requests`; the median user waited 7.7 s and the heaviest over 60 s. The card (`extensions/web/shared/admin-core/src/repositories/user_usage/conversations.rs`) now reads the user's fact rows through `idx_conversation_facts_user`: the recent list is the newest `last_at` with a turn, titled by `conversation_list_title`; a conversation counts in the 30-day window when its last activity does, with its turns and side calls counted whole, and the by-model split groups conversations by their latest turn's model. The request total still counts `ai_requests`. The six reads run in two sequential lanes (`extensions/web/admin/identity/src/services/bridge_profile/assemble.rs`). Measured on production (read-only) for the evidence user: recent list 3.1 ms, totals 3.9 ms, by-model 0.9 ms, against 7.7 s for the old recent list alone. The three statements keep their column names and types, so their `.sqlx` entries are regenerated with the same description; two lines leave `scripts/ledger-reads-baseline.txt`. Tests: `tests/integration/admin-core/src/usage_conversation_summary.rs` (adds a case run with `ai_request_messages` exclusively locked).

- **`/admin/contexts`, `/admin/sessions` and the user pages read `conversation_facts` instead of aggregating the request log on every load** (production, 2026-12-16). Their one statement (`extensions/web/shared/admin-core/src/repositories/conversations/rows/page.sql`) still called `conversation_metrics_for` over every candidate context, titled each row with `conversation_title` (whose last fallback parses the opening prompt out of `ai_request_messages`) and, with a search term, ran that title for every conversation in the window; the by-user view re-read `conversation_requests` for its model and client shares. In production those loads took 16–143 s. The statement now pages, filters and totals the fact rows the `conversation_rollup` job writes, titles them with `conversation_list_title` (generated title, context name, judge title, placeholder — never the opening prompt), and counts the by-user model and client shares over the same rows: a model's requests are those of the conversations whose latest turn used it, and a row's tool calls are the fact row's `tool_calls_intended`. A conversation appears once the rollup has folded it (one tick, as on the Analysis page). Measured on production (read-only): 25–54 ms for the default 30-day list, a search, the by-user view and an all-time sort by cost. `page.sql` leaves `scripts/ledger-reads-baseline.txt`; the `.sqlx` entry is regenerated with the same description. Tests: `tests/integration/admin-core/src/conversation_rows_facts.rs` (runs the page while `ai_requests` and `ai_request_messages` are exclusively locked); the existing list tests rebuild the rollup after seeding.

- **The conversation rollup reads only the governance decisions and tool executions of the sessions it rebuilds** (production, 2026-12-16). `refresh_conversation_facts` attached decisions and executions with one `LEFT JOIN LATERAL` per row filtered by `context in batch OR window found`, which the planner can only answer by scanning `governance_decisions` (855k rows, 13% cache hit) and the whole `tool_activity` ledger on every batch; rollup batches took 10–15 s (13.8 s logged) and the governance CTE alone 7.85 s. The `governance` and `executions` CTEs are now two disjoint branches each: rows whose own context is being rebuilt (`context_id = ANY`, `idx_governance_decisions_context`, `idx_mcp_tool_executions_context_created`), and rows of a rebuilt harness session whose context is not (`session_id`/`trace_id = ANY`, `idx_governance_decisions_rate_limit`, `idx_mcp_tool_executions_trace_id`), the second excluding the first so nothing is counted twice. Measured on production (read-only, a 10-minute batch): both tables are now read by index only (0 rows from the context branch, 1,577 executions from the session branch); the statement's remaining time is the `conversation_requests` view it already shared. No migration: the function is declarative. Test: `tests/integration/admin-core/src/conversation_facts_attach.rs`.

- **Inbound notices: an external system can put a notice in a person's inbox, declared, not coded.** The new `notices` extension (`extensions/notices`) mounts `POST /api/hooks/{source}` and `POST /api/hooks/{source}/{channel}`. Which systems may send and what each may say is `services/config/notices.yaml`: a *source* is a system and how it proves itself (`ed25519`, a signature over `<timestamp>.<raw body>` with its public keys in the file; `header_secret`; or `query_key`, the only thing Odoo's webhook action can send, with the secret named and never written down), its per-minute ceiling and body size; a *channel* is one kind of notice, chosen by body keys or headers (`when`, `when_header`; a key starting with `/` is a JSON pointer), with the fields that enter (anything undeclared is dropped), the recipient (a required e-mail field of the body, never the address), the notification `kind` and the Dynwork `area` that draws it (`drive`, `routines`, `sessions`, checked against the kind's first segment), its attention, its subjects, `title`/`body` templates and the `key` that makes a repeated delivery a no-op. The key is claimed in the new `inbound_notices` table in the same transaction that appends the notification to the outbox; rows older than the source's `remember_hours` are swept on later claims. A declaration that cannot work (a template naming an unprojected field, an optional recipient, a kind its area does not draw, a signature source without a key) fails the boot with its reason. The product tree declares no source, so every address answers 404 until an instance declares one. The Dynapps Agent Farm's signed `json` notifications (`farm.task.failed`, `farm.task.waiting`, `farm.task.finished`) and a GitLab pipeline webhook are declared and exercised as test fixtures (`tests/unit/notices/fixtures/`); the farm needs `owner_email`, `name` and `schedule_id` in its body and its public key in the instance's file. Tests: `tests/unit/notices`.

- **The People roster (`/admin/users`) no longer scans the tool log and the request log on every load** (production, 2026-12-15). Its page and its KPI row join `user_last_seen`, which grouped every signal table whole (`ai_requests`, `user_sessions`, `user_activity`, `plugin_usage_events`, `bridge_sessions` and `mcp_tool_executions`, 1.9 GB in production) on each call; on a cold cache the two statements took 8.2 s and 8.7 s, and 1.5 s warm. Each row's "last conversation" link also ran the `conversation_requests` view per user (40 lateral reads, 53,764 payload lookups). `user_last_seen` (`extensions/web/schema/47_user_last_seen.sql`) now probes each signal per user through its `(user_id, time)` index: the tool signal reads the indexed `created_at` rather than `started_at`, and the session signal groups so the planner keeps `idx_sessions_user_id`. Measured on production's data: 66 ms for every user, 15 ms for one, the same row and source for all 132 users with a signal (three differ by under a second). The roster's last conversation (`page.sql`) reads `conversation_facts` (newest `last_at` with a turn), which gave the same conversation for all 189 users in 0.75 ms; the page leaves `scripts/ledger-reads-baseline.txt`. No migration: the view is declarative and keeps its columns and types. Tests: `tests/integration/admin-core/src/roster_last_seen.rs`.

- **Microsoft 365 calendar times are read in the user's time zone, not UTC** (DynWork issue #57). `d365_create_event` and `d365_update_event` sent every time as `{dateTime, timeZone: "UTC"}`, so an event a model wrote for "10:00" landed at 11:00 in Madrid and its invitations went out at the wrong hour. A time with an offset (`Z`, `+01:00`) is now sent as that instant in UTC; a bare time is read in the new optional `time_zone` argument (IANA or Windows name), else the caller's default zone, else UTC. The caller's default is their profile's `timezone` (`user_settings`, `/admin/profile`) when it is set to anything but UTC, else the instance's `default_time_zone` in the new optional `services/microsoft-365/settings.yaml` (e.g. `default_time_zone: Europe/Madrid`, plain configuration read at start, not a secret). All-day events keep their dates at midnight in that zone, To Do due dates take it too, event reads (`d365_get_event`, the event lists and calendar views) send `Prefer: outlook.timezone` with the caller's zone so the times read back are in the zone written in, Graph's answer to a create or update carries the zone each time was stored in, and the tool descriptions say which zone applies. No migration; without that file and a profile zone the behaviour is UTC, as before. Code: `extensions/mcp/microsoft-365/src/graph/time_zone.rs`, `tools/calendar_event.rs`, `tools/todo.rs`, `server/mod.rs`; tests `tests/unit/mcp/src/m365_calendar_event.rs`, `m365_core_sanitize.rs`.

- **A share bar draws its share.** `.sp-share-bar__fill` declared `--sp-share-pct: 0%` on itself, which outranked the value `components/share-bar` writes on the bar, so every share bar in the console (the requests breakdown, Groups, `/admin/design-system`) was drawn empty. The default now sits on `.sp-share-bar` and the fill inherits it (`storage/files/css/admin/05-meter.css`).

### Removed`.
- Entries are written for the reader who did not make the change: full sentences, what changed
  and **why**, named files/commands/flags where the reader will need them. No bare "updated X".
- Every user-visible or operator-visible change lands in `Unreleased` **in the same commit** as
  the change itself; internal-only refactors are recorded when they alter an API another crate,
  config, or dashboard consumes.
- A release moves the `Unreleased` content under its version heading; `Unreleased` is never
  deleted, only emptied.
- Version numbers track the root workspace `version` in `Cargo.toml`; bridge-only releases are
  prefixed `bridge-` (e.g. `bridge-0.17.1`).

## Unreleased

### Added

- **The Farm console shows how an agent is measured: an Evals column, an Evals section and a hard failure in "Needs attention".** All three read `GET /agents/{slug}/evals`, read-only, the same farm-api call for every surface. The Agents list (`/admin/farm/agents`) gets an Evals column: a platform agent is "not tracked" (it is never measured), an agent whose read failed shows a dash, and otherwise its tone follows what farm-api already computed — an unresolved hard criterion ("failing", the worst), criteria below their threshold, the measurement's own health (`saturated`, `thin`, `never_applies`, `plumbing`; `noise` is informational and never shown), or "on track". An agent's page (`/admin/farm/agents/{slug}`) gets an Evals section: the hard criteria apart from the rest, each with its accuracy and its margin, never a bare percentage, the last failure's reason and when, the action ladder (`draft` in this version) and the agent's own reviewer, if it has one; a platform agent's `403` (`agent_read_only`) leaves the section out, the same shape as its history. The Dashboard's "Needs attention" gets a quality alert for an agent whose hard criterion just failed, read one call per non-platform agent of the catalogue page — farm-api has no list to narrow this one from yet, so unlike the panel's other kinds this one is bounded, not fixed. Every evals read names the agent's own tenant, like any other detail read, never the list's `tenant=*`. A farm-api before this phase answers `404`/`403` and every surface degrades to what it already does for a missing value. Code: `extensions/web/admin/agent-farm/src/{agents_evals,agent_evals_section,attention_quality,models_evals,client/evals}.rs`, `agents.rs`, `agents_view.rs`, `agent_route.rs`, `agent_page.rs`, `attention.rs`, `dashboard.rs`; templates `farm-agents.hbs`, `farm-agent.hbs`; tests `tests/unit/web/src/farm/{evals_pure,agents_pages,dashboard,dashboard_pure}.rs`.

- **A declared notice can also be an event a scheduled task starts on.** A channel of `services/config/notices.yaml` now says what it produces: `notice:` (the inbox notification it already made — `kind`, `area`, `attention`, `recipient`, `subjects`, `title`, `body`), `event:`, or both; a channel that declares neither fails the boot. An `event:` names the type (`<source>.<thing>.<happening>`, at most 128 characters), its one-line `description` and the projected fields a subscriber may `filters:` on, and from the channel's own `fields` and `filters` come the two JSON Schemas the type is served with — the payload schema (closed, `additionalProperties: false`, required where a field is required) and the subscription schema (each filter takes one value of the field's type or a list of them). The new `declared-notices` toolset (`extensions/notices/src/toolset.rs`, hosted by listing it under `toolsets:` in `services/mcp/events.yaml`, where its `access:` decides who may subscribe) declares one event type per such channel in the events server, refuses a subscription whose arguments the schema does not allow, and delivers each event only to the subscriptions whose arguments match its payload. The gate publishes the event before it records the notice, so each half keeps its own idempotency — the event its `(server, name, key)` row, the notice the key it claims — and an interrupted delivery converges when the sender repeats it. A field now says what it is with `type:` (`string` by default, plus `integer`, `number`, `boolean`, `datetime`) and may carry a `description:` for whoever reads the payload schema, so an id is published as a number and a filter on it compares numbers; `normalise.false_is_null` no longer drops a `false` that a boolean field is asking for, and `naive_datetime_is_utc` converts the fields declared as `datetime`. A payload is capped at 16 KiB, the narrowest of the consumers, not core's 64 KiB. Two channels declaring one event name are refused while booting, where the message can name both, instead of by the events server failing to start. Breaking for an instance that declares a source, as the Dynapps ES instance does since the farm's notices: the notice keys move under `notice:`, and the instance's file has to move with the runtime that carries this. The product tree still declares no source. Tests: `tests/unit/notices/src/declared.rs` (the generated schemas, what the gate publishes against them, and which subscription each event reaches), `fixtures/odoo.yaml` (a source that only publishes events).

- **`d365_create_reply_draft`: a reply prepared as a draft inside the original thread** (DynWork issue #60). Microsoft 365 could create a standalone draft (`d365_create_draft`) or send a reply at once (`d365_reply_mail`), but not prepare a reply for the person to review and send from Outlook in the customer's thread. The new tool calls Graph `createReply` / `createReplyAll` (`reply_all`) with the optional `body` as the comment above the quoted message, so the draft keeps the conversation, the quoted history, the recipients and the `RE:` subject, sits in Drafts and is never sent. It answers `draft_id`, `web_link` (Outlook on the web), `conversation_id`, `subject`, `to`, `cc` and `sent: false`; files are added with `d365_add_mail_attachment` on `draft_id`. A write tool, not destructive. The pinned surface fixture gains it (148 tools). Code: `extensions/mcp/microsoft-365/src/tools/mail_reply_draft.rs`, `mail_tools.rs`, `mod.rs`; tests `tests/unit/mcp/src/m365_mail_send.rs`, `fixtures/m365_tools.json`.

- **Authentication docs describe the optional email and password sign-in.** `services/content/documentation/authentication.md` gains "Path 2 — Password sign-in (optional, off by default)": the `password-login.yaml` keys, who creates accounts, lockout and expiry, the one-email-one-method rule and why `link_by_email: true` keeps it off, what exists when it is off, and the DynWork device link; `enterprise-user-access.md` points to it.

- **Platform admins manage password accounts at `/admin/password-accounts`, and an hourly job closes expired ones.** Where `password-login.yaml` turns the email and password sign-in on, a `platform_admin` (an `admin` without it gets 403) lists, creates, resets and disables password accounts; the page and its sidebar entry do not exist otherwise. Creating an account takes an email, a name and an optional expiry in days (prefilled with `default_expiry_days`; empty means never), creates the person through core's user store with an unverified email, gives them `user` plus `allowed_roles` as manual grants and a membership in `default_group` that ends with the account, and shows the generated password once, in the body of that post under `Cache-Control: no-store`, never in a URL, a redirect or a log. A reset shows a new password once and signs the person out; disabling deactivates the person and revokes their sessions, keys, device certificates and bridge codes in the same request. One email has one sign-in method: an email any account already holds (an SSO person's included) is refused, and the sign-in stays off, saying why in the log, while an SSO provider has `link_by_email: true`, since core would let that provider claim the account; with it off core refuses an SSO sign-in with a password account's email (`email_in_use`). The new `password_login_expiry` job (`services/scheduler/config.yaml`, hourly) closes every account past its expiry the same way. Code: `extensions/web/admin/identity/src/{handlers/password_accounts,routes/password_accounts_ssr,services/password_accounts}.rs`, `password_login_config.rs` (`beside_sso`), `extensions/web/jobs/src/password_login_expiry.rs`, `storage/files/admin/templates/password-accounts.hbs`, `storage/files/js/pages/admin-password-accounts.js`; tests `tests/contract/admin/src/password_accounts{,_lifecycle}_contract.rs`, `tests/integration/admin-core/src/sso_password_account.rs`, `tests/unit/web/src/password_accounts_pure.rs`.

- **The device link signs a stale password session in again on the login page.** A device link that carries a UI session and meets a sign-in older than a day, or one with no `auth_time`, still goes to `/admin/auth/entra/start?max_age=86399` for a person without a password credential where Entra is configured. A person who holds a password credential (a row in `password_credentials`), on any instance, and everyone on an instance without Entra, now go to `/admin/login?redirect=<the link's path and query, percent-encoded>&reauth=1` instead, so the email and password form signs the person in again over the stale session and brings them back to the same link; the code it then issues carries `ui_authenticated_at` = the moment of that sign-in. The route is decided per person: an instance may run Entra and password sign-in side by side (with `link_by_email: false`), and a password account cannot sign in with Entra. The platform crate does not depend on identity, so the composition root builds a `FreshSignIn` (`bridge_fresh_sign_in`: whether Entra is enabled, plus identity's `has_password_sign_in` read on the write pool, now listed in `scripts/lint-authoritative-reads.sh`) and passes it to `bridge_auth_ssr_router`. Code: `extensions/web/admin/platform/src/handlers/ssr/ssr_bridge_device_link_ui.rs`, `routes/ssr_bridge.rs`, `extensions/web/src/router/admin/ssr.rs`, `extensions/web/admin/identity/src/repositories/password_accounts.rs`; test `tests/contract/admin/src/bridge_device_link_password_contract.rs`.

- **Sign in with an email and password, where `password-login.yaml` turns it on.** With `services/web/config/password-login.yaml` set to `enabled: true`, `/admin/login` shows an email and password form and `POST /admin/auth/password/login` signs the person in with the same browser session Entra's sign-in mints (`browser_session`, `auth_time` the moment of the sign-in), sets the `access_token` cookie and goes on to the form's `redirect` (a path on this host only; anything else lands on `/admin`). A wrong password, an unknown email and a locked account all come back to `/admin/login?password=invalid`, so the page never says whether an account exists; `expired` and `disabled` are told only to the right password. The post must come from the instance's own origin (403 otherwise). `/admin/login?reauth=1` renders the form even over an existing session, so a stale sign-in can be refreshed. Without the file, or with `enabled: false`, the route is not mounted and the page is unchanged. The sign-in page's `redirect` now also refuses `/\…` and anything that is not visible ASCII, and the page explains `?password=` and `?dev=invalid` refusals. Code: `extensions/web/admin/identity/src/handlers/password_login.rs`, `routes/public.rs`, `extensions/web/src/router/admin/{login,ssr}.rs`, `storage/files/admin/templates/login.hbs`, `storage/files/js/pages/admin-login.js`; tests `tests/contract/admin/src/{password_login_contract,login_contract}.rs`.

- **The store behind an email and password sign-in, off by default.** Migration 030 adds `password_credentials` (one row per person, deleted with them): an argon2id hash of the password and nothing else about it, an optional expiry, a failure count with a lock, and a disable time. The identity crate can store, check, reset and disable a credential and list the accounts and the expired ones (`repositories::password_login`, `repositories::password_accounts`); a check costs the same argon2 work for an unknown email as for a wrong password, and both answer the same; the failure that reaches the limit locks the account and restarts the count in one `UPDATE`. `password_secret` generates 20-character passwords without look-alike characters. `services/web/config/password-login.yaml` (`enabled`, `lockout.max_failures` 5, `lockout.lock_minutes` 15, `allowed_roles`, `default_group`, `default_expiry_days`) switches the sign-in on; a missing, empty or unusable file means off, and a file whose `allowed_roles` names `admin`, `platform_admin`, `super_admin` or an unknown role is refused, so a password account can never manage the instance. Nothing is exposed over HTTP yet, and an instance without the file is unchanged. `argon2` 0.6 joins the workspace at the version webauthn already locks. Code: `extensions/web/admin/identity/src/{password_login_config,password_secret}.rs`, `repositories/{password_login,password_accounts}.rs`; tests `tests/unit/web/src/password_login_pure.rs`, `tests/contract/admin/src/password_login_store_contract.rs`.
- **The Farm console's Agents pages are redesigned in the kit, with filters farm-api applies.** The list (`/admin/farm/agents`) has scope tabs with counts (All, Personal, Team, Shared, Platform; a team agent with `sharing` is shared), a window (24h, 7d, 30d) and a ribbon whose every filter is a parameter of `GET /agents`: tenant, owner or creator (`created_by`), `model`, `image` (`default`/`custom`), `has_schedule` and text (`q`); it pages by cursor and keeps the filters. Each row says who owns it (a personal agent's owner, a shared one's editors and runners, a team one's tenant admins), its model and whether it runs on its own image, its schedules (farm-api's `schedules_count`, or counted from one schedules list when farm-api does not send it), its last run, runs and success and spend in the window (grouped from the window's light listing, `GET /tasks/gateway-sessions`, and priced in systemprompt) and its last change (`updated_at`, `updated_by`), each linking to the view filtered by the agent. An agent's page (`/admin/farm/agents/{slug}`) adds the window in number tiles, its configuration (image default or custom, permission ceiling, limits; credentials, MCP servers and environment variables by name only; a personal agent's instructions never), who it is shared with, its schedules (`GET /schedules?agent=`), its recent runs (`GET /tasks?agent_id=`) and its history (`GET /agents/{slug}/history`), which is left out, not reported, when farm-api answers `403` to the viewer. A slug that is not one reaches no farm-api call. A farm-api without the new parameters or fields still works: they are ignored or default. Code: `extensions/web/admin/agent-farm/src/{agents,agent_route,agent_page,agents_view,agents_who,agents_stats,models_agents,client/agents}.rs`; tests `tests/unit/web/src/farm/{agents_pages,agents_pure}.rs`.

- **The Farm console's Dashboard and Tenants pages are redesigned in the kit.** Both summarise a window (24h, 7d by default, 30d) read from farm-api's light listing (`GET /tasks/gateway-sessions`, falling back to `GET /tasks`) and price it in systemprompt. The Dashboard (`/admin/farm`) shows number tiles that are the filter they name (tasks, success rate, spend, running now with the queue, failed), runs per day by how they ended (`components/svg-line-chart`), a "Needs attention" panel and a catalogue row (tenants, agents and how many are shared, schedules active and paused, credentials and how many expire within 30 days). The panel lists runs waiting for an answer, the window's failed runs, paused schedules with their reason and credentials that expire soon. Each list is narrowed by farm-api (`waiting_input=true`, `state=failed`, `state=paused`, `expires_before`), and every item is checked again here so an older farm-api that ignores a filter shows less, never something that does not need attention. "By person" (tasks, success, failed, spend, the agent each person used most, a link to their tasks) is shown only to whoever reads other people's runs: the owner of the tenant, a department lead or a platform reader. Tenants (`/admin/farm/tenants`) has one row per tenant: what runs and waits now, tasks per day (`components/sparkline`), tasks, failed runs and spend in the window, each a link to the filtered view, and a total. Its Schedules and Concurrency quota columns are capacity figures: they are drawn only for a tenant admin or a platform reader, only from the quotas farm-api sends (`tenants[].quotas` in `whoami` for a platform reader, the top-level `quotas` of their own tenant for a tenant admin; every part optional), flagged near the cap at 90 %. Anybody else gets no quota column at all. Code: `extensions/web/admin/agent-farm/src/{dashboard,dashboard_view,dashboard_tiles,attention,tenants,tenants_view,window,people}.rs`; tests `tests/unit/web/src/farm/{dashboard,dashboard_pure,tenants}.rs`.

- **The Farm console's Credentials, Tasks and Schedules pages filter on farm-api, and Cost is redesigned.** Each list now carries the redesign kit: a segmented control (credential level, task state, schedule state, with counts when farm-api returns `total`), the shared filter ribbon (`components/filter-ribbon`) and a cursor footer (`partials/farm/pager.hbs`) whose links keep every filter. Every filter is a query parameter of farm-api, never a filter over what it returned: Credentials sends `scope=personal,shared,agent` (the agent level was never read before), `type`, `created_by`, `agent`, `q`, `limit` and `cursor`, with `owner=all` as before; Tasks sends `state` (Active is `queued,running`), `agent_id`, `owner`, `run_as`, `origin`, `schedule_id`, `q` and `since`/`until` from a 24h/7d/30d window or a `from`/`to`; Schedules sends `state`, `agent`, `owner`, `kind` (`cron`/`event`), `q`, `limit` and `cursor`. New columns: who created each credential (its owner, or who stored a team's or an agent's first) and the agent it belongs to, with expiry flagged within 30 days; on tasks "Launched by" (`launched_by`, which every reader gets, instead of `owner`, which only an admin got) and "Runs as", flagged when it is another account, the origin and the schedule that fired it, and a count past farm-api's cap shown as "10,000+"; on schedules the name, the kind (cron expression, `server · event`, or manual for one fired by hand only), the last result and why a paused one is paused. Cost (`/admin/farm/cost`) is now number tiles (spend, tasks, cost per task and median, spent on failed tasks, tasks with no gateway session), spend per day as bars, and one breakdown at a time (person, agent or tenant) with each row's share and a link to its tasks in the same window; it reads farm-api's light listing `GET /tasks/gateway-sessions` (1000 a page, narrowed to the person and agent chosen) and falls back to `GET /tasks` on a farm-api without it. A farm-api that predates the list filters still works: unknown parameters are ignored, several credential scopes at once (`422`) are read one by one, models default every new field. `RibbonView` moves from the analytics crate to `systemprompt_web_admin_core::ssr::types::ribbon` so both domains use it. Code: `extensions/web/admin/agent-farm/src/{filters,client/lists,credentials*,tasks_*,schedules*,cost*,models_lists}.rs`; tests `tests/unit/web/src/farm/filter_pages.rs` and the updated farm suites.

- **A stylesheet-integrity gate catches a sheet a browser cannot parse, or that no page loads.** `tests/unit/web/src/stylesheet_integrity.rs` reads every stylesheet under `storage/files/css/` and holds two rules at zero: no comment left open and no `*/` with no comment open (a comment cut in half by a file split turns every rule in between into comment), and no `{` left open or `}` with nothing to close (a stray or missing brace swallows the rules after it, in the sheet and in the concatenated `admin-bundle.css`). A third test holds every stylesheet the web extension publishes under `css/` to a `<link>` in some admin or site template, so a sheet cannot ship and never load; `css/requirements-review.css`, unlinked since before the redesign, is the one named exception. The governance redesign's line-limit splits hit all three while every other gate stayed green: the base `.sp-btn`, the topbar search and the form fields lost their styles, and the front page shipped `homepage-window.css` without linking it. The detectors carry their own tests; the gate is a port of the redesign's `check-repo-standards.mjs`.

- **A design-rules gate keeps the console's one design language from drifting.** `tests/unit/web/src/design_rules.rs`, next to `admin_css_classes.rs`, reads every stylesheet under `storage/files/css/admin/` and holds three rules at zero, with no exemption list: no colour, radius, shadow or font value written by hand outside the token files `01-tokens-*.css` (a value is judged once its `var(--sp-*)` references are taken out, so `color-mix()` and relative colours over tokens pass, and the fallback in `var(--sp-x, #fff)` does not); no page stylesheet (`20-`, `3x-`, `7x-`, `8x-`, `90-`) deciding how something looks (colour, border, type, opacity…) with a fixed value; and no `.sp-x` / `.sp-x__y` block defined as a standalone selector in two zones (all system sheets `00-`–`10-` are one zone, each page its own), the collision that once gave the overview's `.sp-live` pill the Drive live page's `min-block-size: 60vh`. A failure names the file, the line and the value. It is a port of the redesign's `check-design-rules.mjs`; the detectors carry their own tests, and the gate was made to fail on purpose (a hex and a duplicated `.sp-card` in a page sheet) before it was committed. The public site's stylesheets (front page, docs, skills) are not covered.

- **`/admin/design-system`, the live kit.** An admin-only page (`ssr_design_system.rs`, `templates/design-system.hbs`) that draws every shared component of the redesign (figure tile, status strip, entity row, tag, segmented control, steps, drawer, toast, buttons, forms, tables, notices) with its variants and its catalogue code `G01`…, from the same partials and stylesheets the pages use, so a change to a component shows here first. Anyone else gets the console's HTML forbidden page.

- **A web link in a live Drive page opens, by the viewer's click.** A click on a link in a page that declares capabilities did nothing, on the web Drive and in DynWork desktop: the page's sandbox (`allow-scripts` only) gives it no popups and no navigation, and the shell answered MCP Apps' `ui/open-link` with `-32601`. The page runtime now sends a click by the person on an `http:` or `https:` link to the viewer (`link.open`, with whether Shift was held and the clicked line of the link in the frame, for a native client's link menu), and the shell shows the whole address in its own prompt, with Cancel, Copy link and Open link. Open link is the shell's own link, so the link opens in a new tab only by the viewer's click, with no opener and no referrer. A link to a place in the same page, a click the page handled itself, a `download` link and any other scheme are left to the page; a link with a user name or password is not shown. The shell also answers `ui/open-link` from a page written as an MCP App (`{}` once opened, `-32000` otherwise) and announces `hostCapabilities.openLinks` in `ui/initialize`. The frame's sandbox and policy do not change. A plain HTML document (no capabilities, served by core's `/rendered`) has no runtime, so its links still do not open. A native client answers `link.open` its own way; one that does not know it keeps today's behaviour. Nothing to configure. Code: `storage/files/js/workspace/live/{runtime-use,router,bridge,prompts}.js`, `storage/files/css/admin/31-live-page.css`; tests `tests/bridge/live-runtime.test.mjs`, `tests/bridge/live-shell.test.mjs`.

- **The Brain names people with their avatars.** `GET /api/dynbrain/v1/people` gives each person an `avatar`, an article's `GET/PUT grants` gives each grant to a user an `avatar`, and `GET /articles/{id}/metadata` (and the `brain` server's `metadata` tool) gives each item `author_avatar` and `editor_avatar`, so DynWork can picture the people of an article instead of their initials. In a native instance the avatar is the `avatar_url` the person set on the admin's profile page (`user_settings`); without one the field is left out, so native answers are unchanged for people without one. In proxy mode it is what the source's `people`, `access` and `metadata` tools give (a small inline image or `false`), passed on as it came. Only an `https:` link or a `data:image/…` URI is ever passed on; any other avatar (`http:`, `javascript:`, a relative path) is dropped, and in the source's metadata becomes `false`. No migration and nothing to configure. Code: `extensions/dynbrain/src/brain/avatar.rs`, `brain/native/people.rs`, `brain/proxy/access.rs`; tests `tests/unit/dynbrain/src/proxy.rs`, `tests/integration/dynbrain/src/{http_people,http_read,proxy,proxy_access}.rs`.

- **MCP Events (SEP-3415) through a new `events` server.** Core 0.88.0 carries the events (see Changed), so DynWork's tasks that start on an event run against Governance. `systemprompt-mcp-events` (port 5016, `services/mcp/events.yaml`, `oauth.required`, platform admins only, through `mcp_server/events` in `services/access-control/rules.yaml`, while it hosts nothing but the demo; it opens to every signed-in role with the first business toolset) has no hand-written server: core's toolset host serves the toolsets its deployment lists and answers `events/list` and `events/stream` for those that declare event types, each event type to the callers its toolset's access admits. It ships with core's `demo-events`, a `tick` a minute for a client to exercise the stream end to end; business toolsets (Odoo, Microsoft 365) register with `submit_toolset!`, are linked into this binary and are listed in the deployment's `events.yaml`. Streams are bounded by the profile's `mcp_events` block (core defaults: heartbeat 30 s, a clean close after an hour, 32 streams per person and server, 256 per service account). The root and tests workspaces move to jsonwebtoken 12 with core, and the bridge's lockfile takes `curve25519-dalek` 5.1.0; which takes `ed25519-dalek` 2 and `curve25519-dalek` 4.1.3 out of the lockfiles and lifts `curve25519-dalek` 5.0.0 to 5.1.0, clearing RUSTSEC-2026-0620 (AVX-512 scalar multiplication) for `just supply-chain` without the ignore `deny.toml` and `.cargo/audit.toml` carried for 4.1.3, now removed; `EncodingKey::from_secret` now returns a `Result`. The tests workspace no longer patches `systemprompt-slack` and `systemprompt-teams`, which nothing in it uses, so its lockfile carries no `[[patch.unused]]`.

- **The Brain finds people to give access to, and a proxy instance manages an article's access at its source.** `GET /api/dynbrain/v1/people?query=&limit=` answers `{"people": [{"id", "name", "email"}]}`: in a native instance the active people of this instance (no suspended or service account) found by the words their name, email or id starts with, as the Drive's sharing dialog finds them (core's user directory, 20 by default, at most 50); in proxy mode the source's `people` tool, as the person, with its ids as text. In proxy mode an article's `GET/PUT grants` and `PUT inherit` no longer answer `409 managed_at_source` when the instance maps the new operations `access` and `access_set` (`services/config/dynbrain.yaml`, with `args: { article_id: <the source's name> }`): they read and change the access at the source as the person and answer the native `Grants` shape, plus each grant's `name` and `email`, `"levels": ["read", "write", "none"]` and `everyone` (the level of whoever has no grant of their own). A group or role grant, or `manage`, is `400 invalid` there; a `PUT` sends only what changes, with `remove` for an own grant left out, and nothing when nothing changes; a space's grants stay `managed_at_source`. The three operations are REST-only (`Operation::ACCESS`), never tools of the `brain` server. An instance without them in its mapping behaves as before. No migration.

- **The admin has a Brain section.** `/admin/brain` (sidebar group "Brain", console admins only) shows the instance's whole Brain: Overview (native or proxy, documents indexed, chunks, embeddings and synopses pending, errors, providers and models, the 0.70 confidence threshold, searches with no result and the embedding cost of the period), Spaces (every space and article as a collapsible tree), an article page with tabs Content, Chunks (heading path, words, text-search configuration, code, embedding state and fingerprint, and per chunk the contextual prefix, synopsis and text), Ingest (the five steps, jobs with attempts and last error, Reindex and Retry), Files, Access (own and effective grants, and a form to add, change or remove an own row), Usage and History, a Search lab (`/admin/brain/search`: the rank and score of the vector and keyword arms, RRF, reranker, what deduplication drops and why, the answer context over 25,000 characters, timings, "Run as" another person's permissions), the global ingest queue with Retry, and Usage (documents returned and cited, searches with no result, embedding cost; counts only). Every lab run, Reindex, Retry and access change leaves a row in the new table `dynbrain_admin_audit`; searches and answers now also leave a row in `dynbrain_search_log` (query text, space and article ids, never a person). On a proxy instance the tree, the document and the files read through the Brain's operations and the technical pages say the index lives at the source and query no table. Operators: nothing to configure; the two new tables are created at start. Code: `extensions/web/admin/brain/` (README), the new `explain` of the retriever in `extensions/dynbrain/src/search/service/explain.rs`, `extensions/dynbrain/src/console.rs`; tests `tests/integration/admin-brain`.

- **The Brain can answer from another documentation server (proxy mode).** `services/config/dynbrain.yaml` (new, read by core as the `dynbrain` extension's config block and validated at startup) sets `mode: native` (the default, shipped) or `mode: proxy`. In proxy mode the REST API and the `brain` MCP server answer each of the eighteen operations by calling the tool of a declared external MCP server that the file maps it to (`tool`, renamed `args`, `fixed` constants; an unmapped operation is `unavailable`), as the person who asks: core's MCP client sends the person's identity token through the server's `external_auth`. The source's answer is returned as it came; its refusals become `forbidden`, `not_found`, `invalid` or `unavailable` with its message; grants answer `409 managed_at_source`. `get` renames the source's file URLs (`proxy.file_urls`) and relative paths to `asset://<id>` with the source's links in `asset_urls`, and `GET /api/dynbrain/v1/assets/{id}` redirects to the source's link. An instance is native or proxy, never both. File links of native instances are now signed with the new instance secret `dynbrain_links` (32 random bytes) instead of a key derived from the manifest seed, so links handed out by the `brain` server open the API's download route. Operators: add `dynbrain_links` to every instance (it is granted to `brain` in `services/mcp/brain.yaml`; a missing one keeps `brain` from starting, and the API's files answer `unavailable`); in proxy mode also grant `custom:mcp_credential_broker_secret` to `brain`. Code: `extensions/dynbrain/src/config.rs`, `brain/operation.rs`, `brain/proxy/`, described in `extensions/dynbrain/README.md` (Native mode and proxy mode); tests `tests/integration/dynbrain/src/proxy*.rs`, `tests/unit/dynbrain/src/proxy.rs`.
- **The Brain has an MCP server (`brain`).** A new internal server, `systemprompt-mcp-brain` on port 5014 (`services/mcp/brain.yaml`, `oauth.required`, no toolsets), serves the Brain's eighteen operations as tools without a prefix (`search`, `answer`, `get`, `list_spaces`, `list`, `outline`, `export`, `metadata`, `metadata_schema`, `create`, `create_tree`, `update`, `move`, `trash`, `request_upload`, `asset_list`, `asset_link`, `asset_upload`); a client lists them with the server's name, as `brain_search`. Every tool runs as the signed-in person with the `docs_*` field names and guidance, and a call with no person is refused. The server fills the search's query embedder itself from an AI service built on its granted secrets. Operators: the binary is in the image and in `CI_SERVER_BINS`; `mcp_server/brain` in `services/access-control/rules.yaml` opens it to every signed-in role; grant `cohere` to it if searches should be reranked (until then `search` is `unrated`) and `custom:dynbrain_links` on a native instance if files should be served (until then the file tools say files are not available). Code: `extensions/mcp/brain/`; tests `tests/unit/mcp-brain`, `tests/integration/mcp-brain`, in the `just` filters.
- **The Brain searches and answers (`dynbrain`).** `POST /api/dynbrain/v1/search` and `POST /api/dynbrain/v1/answer` no longer answer `unavailable`: they run dynbrain's hybrid retrieval over the native index. A pgvector arm and a full-text arm (100 candidates each) keep the reader's access inside their SQL, so nothing a person cannot read is ever ranked, and are fused by Reciprocal Rank Fusion (k = 60), reranked by Cohere `rerank-v3.5` when the instance has the `cohere` secret (fail-open, with a circuit breaker of 60 s doubling to 900 s), reduced to one passage per document, and rated `high`, `low` (below 0.70, with dynbrain's note) or `unrated`. Query vectors are cached by `sha1(provider:model:query)` for 30 days. `answer` returns the assembled context (`[n] title (path, lang=xx)` blocks, 25,000 characters per document, chunks whole and in reading order) with its citations and calls no model. Paths now hide ancestors the reader cannot read (`…`), list reads take the access of a whole space in one query, and a list's `where` names declared properties only, with `false` meaning not set. Operators: add the `cohere` secret to enable reranking; without it searches are `unrated`.
- **The Brain's native store (`extensions/dynbrain`).** A new extension, linked into the binary, keeps documentation in Governance itself: spaces (`dynbrain_space`, with their languages and a typed property schema), an article tree per space (`dynbrain_article`, with position, icon, retrieval mode and a trash that takes a subtree with it), one variant per language (`dynbrain_article_variant`: title, description, Markdown body, free front matter kept as written, typed property values and a content hash) and an append-only history (`dynbrain_article_revision`, written in the same transaction as every variant write; a trigger refuses updates). Property values are checked on write against the space's schema (boolean, integer, float, text, char, date, datetime, selection, tags, user, link). Permissions are grants of none, read, write or manage to a user, a role or a group, on a space or on one of its articles (`dynbrain_grant`): an article inherits its parent's (or its space's) effective access unless its `inherit_access` is off, its own grants add to that, an own grant for an inherited subject replaces its level, an own `none` takes the subject away for the subtree, and turning inheritance off can first copy what was inherited as own grants (`set_inherit` with `copy_inherited`); the space's creator and the `admin` role manage everything, and nothing else is granted by default. The resolved result is the access closure `dynbrain_access`, rewritten for the affected articles in the same transaction as every grant change, inheritance switch, new article or move, and read by `BrainRepository::find_level` (user, roles and live group memberships, active accounts only). The schema also creates the retrieval tables the next phases fill: `dynbrain_chunk` (`heading_path`, synopsis, a generated `search_vector` over the language's text-search configuration, `vector(1536)` embeddings with their fingerprint, HNSW, GIN and pending indexes), `dynbrain_rag_rule` (eligibility, denied by default), `dynbrain_index_job` (an idempotent queue by content hash) and `dynbrain_query_cache`. There is no HTTP API or MCP server yet. Code: `extensions/dynbrain/` (described in its `README.md`); tests `tests/unit/dynbrain`, `tests/integration/dynbrain`, both now in the `just test-unit` and `just test-integration` filters.
- **The Brain's operations and REST API (`/api/dynbrain/v1`).** `dynbrain` now has the `Brain` trait, the contract every transport shares, and `NativeBrain`, its implementation over the native store. Each operation runs as the person who asks and checks their access first: an article or space they cannot read is `404`, one they can read but not change is `403`, and nothing is written before the check. The operations use the field names of the `docs_*` tools (`get`, `list_spaces`, `list`, `outline` cut at `max_nodes` with `truncated` and `hint`, `export` as Markdown, `metadata`, `metadata_schema`, `create`, `create_tree`, `update`, `move`, `trash`) plus the permission ones (space and article grants, and the `inherit_access` switch with `copy_inherited`); `none` is accepted as a grant and never listed as access. `search` and `answer` answer `503 unavailable` until the retrieval phases. The routes are mounted at `/api/dynbrain/v1` and authenticated like the chats routes: the DynWork desktop JWT or the JWT of a live phone, always as a person (`extensions/dynbrain/README.md` has the table). A space's level (owner, `admin` role, or the space-level grants for the user, their roles or their groups) is read by the new `BrainRepository::find_space_level`, with its `.sqlx` entry. `DynbrainExtension` now holds the router state, so it is no longer `Copy`.
- **The Brain's articles carry files.** In a native instance an article now has files (images, PDFs, spreadsheets), uploaded out of the tool channel and linked from its Markdown as `asset://<id>`. `POST /api/dynbrain/v1/articles/{id}/assets/upload-url` (needs `write`) answers a one-time upload URL bound to the person, valid 15 minutes, with a 25 MB limit; the file is POSTed to it as the raw body with no bearer, and `POST articles/{id}/assets` `{upload_id, filename, lang}` adopts it as a file of the article (an upload id works once, and only for its owner). `GET articles/{id}/assets` lists the files, `GET assets/{id}/link` gives a signed download URL valid 10 minutes (`not_found` for a file the person cannot read, the same as a missing one), `GET assets/{id}` serves a file to its reader with their JWT, and `GET assets/{id}/raw?exp=&sig=` serves it to the holder of a signed URL. `get` and `export` now add `asset_urls` (`{"asset://<id>": signed URL}`) for each file the text names and the person reads; the stored Markdown never holds a URL. The bytes go to core's file storage under `dynbrain/` (S3 in production, the same store as chat uploads), with nothing to configure; the new tables `dynbrain_upload` and `dynbrain_asset` (schema `02_dynbrain_assets.sql`) keep only the storage reference. A file's type is read from its bytes; only PNG, JPEG, GIF and WebP are shown inline, and everything else, SVG and HTML included, is served as an attachment with `nosniff` and `Content-Security-Policy: sandbox`. Links are HMAC-signed with a key derived from the instance's manifest signing seed, because core's signed links serve only its own document store. Trashed files and files of trashed articles are not served. Code: `extensions/dynbrain/src/assets/`, `brain/native/files.rs`, `brain/native/serve.rs`, `router/assets.rs`; described in `extensions/dynbrain/README.md` (Files); tests `tests/integration/dynbrain/src/http_assets.rs`, `http_asset_denials.rs`, `tests/unit/dynbrain/src/assets.rs`.
- **The Brain indexes what is written (`dynbrain`).** Writing a variant of a native article queues it, and the new scheduler jobs `dynbrain_index` (every two minutes, under a lease) and `dynbrain_upload_purge` (04:15 UTC) do the work. Indexing is dynbrain's process: eligibility denied by default (the article's mode, then the first matching `dynbrain_rag_rule`), a Rust port of its chunker (300 words, 50 of overlap, the heading path of each chunk, `asset://` references replaced by their alt text), a one-sentence Claude Haiku synopsis for chunks with no heading, and `text-embedding-3-large` embeddings at 1536 dimensions in batches of 50 that split in half when refused, with a `provider:model:dims` fingerprint and the cost of each request in `dynbrain_embedding_usage`. The catalog gains the `openai` provider, credential (secret `openai`) and model; without the key the chunks wait unembedded. The purge job deletes uploads whose link expired a day ago and that no article adopted, with their bytes.
- **The artifacts broker serves a native client that draws live pages itself.** Every route under `/api/v1/artifacts/{document_id}/` (manifest, permissions read, decide and revoke, `mcp/call`, `mcp/approve`, `mcp/tools`, `mcp/describe`, `mcp/invalidate`, `artifact/publish`) now also takes the person's `ui` session as `Authorization: Bearer`, checked exactly as the session handoff checks it (`ui` audience, `ui_session` in the shape core gives it, a session id and a sign-in time); a bearer request needs no Origin check, and any other bearer (an agent's, the bridge's, an API key, a Device key, the web session as a bearer) is still `401 reauth`. Core's MCP proxy never admits `ui`, so for those calls the broker mints a web session for the person with core's `mint_browser_session`, carrying the `ui` session's own sign-in time, and keeps it per `ui` session until two minutes before it expires; it is presented only to the proxy and never answered, logged or shown by `Debug`. New `GET /api/v1/artifacts/{document_id}/page[?revision=]` answers the page as the shell's frame gets it (built by the same code, now `artifacts/page.rs`): the HTML with the runtime inlined, the frame's policy in `Content-Security-Policy` and the revision in `X-Revision`, to a person who may read the frame (404 otherwise); its runtime is given no origins, so it answers only to its parent window, the client. A client such as DynWork desktop puts that policy in a sandboxed `srcdoc` frame's `<meta>` and draws the page without the embedded shell or the handoff. The `ui` bearer check is now shared (`routes/person_session.rs`) by the handoff and the broker; the manifest read additionally requires a sign-in time. Code: `extensions/web/admin/platform/src/artifacts/`, `extensions/web/admin/platform/src/routes/person_session.rs`; described in `docs/drive.md` (Native clients); contract test `tests/contract/admin/src/artifacts_broker/native.rs`.
- **Live pages name their connectors.** `GET .../manifest` and `GET .../permissions` now answer `servers: [{id, name}]` for each declared server, and the web shell's consent prompt, write confirmation, permissions panel and reconnect hint show the name instead of the id. The name is the server's new optional `display_name` in `services/documents/live-pages.yaml`, else its connector's `display_name` in `services/mcp/`, else its id; core keeps a display name only on a connector, which an internal server cannot have, so Dynapps ships «Microsoft 365» and «Drive» in the live-pages policy and `dynapps-odoo` and `dynbrain` keep their connector's «Dynapps Odoo» and «DynBrain». Operators: copy the two `display_name` lines to a deployment's own `documents/live-pages.yaml`. Code: `extensions/web/admin/platform/src/artifacts/policy.rs`, `live_pages.rs`, `storage/files/js/workspace/live/prompts.js`, `bridge.js`, `shell.js`; tests `tests/bridge/live-shell.test.mjs`, `tests/contract/admin/src/artifacts_broker/native.rs`.
- **The Drive's editor page has an embed mode.** `/drive/{document_id}?embed=1` leaves out the home link, the name menu and format badge and the notification bell, and marks `<html data-embed>`. The navigation rail (the document's own outline, sheet tabs or slides), the save status, presence, Comments, Present, Details and Share buttons, the drawer and the editor with its own toolbar stay. A command that would leave the page (`leaves: true` in `workspace/commands.js`: back to Drive, block editor, make a copy, move to trash) is neither listed nor run, and the "access removed" link opens in a new tab. A client that shows the page as a view of its own (DynWork desktop) no longer draws a second app chrome around the editor. Without the parameter the page is as before, and without a web session the Drive's gate keeps `?embed=1` in the way back from `/admin/login`. The workspace and the live shell now share one `EmbedQuery` extractor.
- **DynWork's person session opens a web session for the viewer shell (session handoff).** The artifacts broker and the shell take only the web login's cookie, because core's MCP proxy never admits a person's `ui` session, and the core stays as it is; so a client that holds the `ui` session now turns it into a real web session for the view that shows the shell. `POST /api/v1/drive/handoff` `{path}`, with the person's live `ui` session as the bearer and nothing else (a web cookie, an agent's bearer, an API key or a Device key is `401 reauth`; a path that does not resolve under `/drive/` on this site is `400`), answers `{url}` with a one-shot code: 32 random bytes, stored only as their SHA-256 in the new table `drive_handoffs` (migration `029_drive_handoffs.sql`), bound to the person, the path and the `ui` session's sign-in time, valid 60 s and once, with no grace. `GET /drive/handoff?code=…&path=…` deletes the code as it reads it, mints a web session with core's `mint_browser_session` carrying the `ui` session's own sign-in time (never the redeem's, so the web's freshness and step-up rules still apply), sets the cookie with core's own `session_cookie_redirect` as the SSO callback does, records the login in `user_activity` marked `metadata.via = "dynwork_handoff"`, and answers `303` to the code's path; every failure is the same `303` to the web login with the path as `redirect`. Both routes are mounted on every profile, production included. Code: `extensions/web/admin/platform/src/handoff/`, `extensions/web/admin/platform/src/repositories/drive_handoffs.rs`; described in `docs/drive.md` (The session handoff); contract test `tests/contract/admin/src/artifacts_broker/handoff.rs`.
- **Live Drive pages run in a sandbox with their own runtime, and the viewer shell asks the viewer.** `/drive/{document_id}/live/frame` serves a live page's HTML with the page runtime inlined before any page script: `window.governance.use(name)`, with `window.claude` as the same frozen object, following Anthropic's artifact runtime contract 0.2.99 (`permissions`, `mcp` with `callTool`, `watchTool`, `listTools`, `server`, `describeTool` and `invalidate`, `user`, and `artifact.publish`; `null` after 10 s with no host; the contract's error codes). The frame is an opaque-origin sandbox (`sandbox allow-scripts`, never `allow-same-origin`) with `connect-src 'none'` and `frame-ancestors 'self'`; whether the page's own scripts run is the document's `files.documents.renderedHtml` tier, as on `/rendered`. `/drive/{document_id}/live` is the viewer shell: it frames the page, reads only that frame's messages (the runtime's and MCP Apps `tools/call`), runs them through the artifacts broker with the viewer's web session (which never reaches the frame), asks the viewer before a first call on each connector and for every write with the server, tool and input named (a page's first call on a connector asks once: that Allow opens the connector and approves the call), and offers a permissions panel and a status line; `?embed=1` leaves the bar out for clients, and without a web session the shell goes to the web login and back. The web Drive's workspace shows a document that declares capabilities through the same shell instead of `/rendered`. New `GET /api/v1/artifacts/{document_id}/manifest` (`{declared, capabilities, contract, live_url}`) for clients deciding to open the shell, readable with the web session or the person's `ui` bearer; `GET .../permissions` now also answers `viewer: {id, name, email, owner}`. Code: `storage/files/js/workspace/live/`, `extensions/web/admin/platform/src/handlers/ssr/drive/live.rs`, `live_frame.rs`, `extensions/web/admin/platform/src/artifacts/manifest_read.rs`; described in `docs/drive.md` (The page runtime and the viewer shell); tests `tests/bridge/live-runtime.test.mjs`, `tests/bridge/live-shell.test.mjs` and `tests/contract/admin/src/artifacts_broker/live.rs`.
- **A live Drive page declares what it calls, each viewer allows it, and writes are approved call by call.** The agent declares a page's capabilities with `capabilities` on the `documents` server's `documents_create`, `documents_import`, `documents_edit` and `documents_update` (`{mcp: {servers: [{server, tools}]}, artifact: {publish?}, user: {scopes?}}`, the shape of Anthropic's artifact runtime 0.2.99; `{}` clears it, leaving it out keeps it; `documents_guide` topic `live_pages` explains it, with `window.governance.use` and its alias `window.claude.use`). A declaration is checked before anything is written: every server exists and is on, the operator's policy allows it and each tool, and the server lists each tool for the declaring person (asked through the MCP proxy with the agent's own bearer); only an HTML page the caller may edit records one. The operator's policy is the new `services/documents/live-pages.yaml` (Dynapps defaults: `dynapps-odoo`, `microsoft-365` and `dynbrain` whole, the Drive's read tools on `documents`; `systemprompt` and `dynapps-farm` closed; read at start, so a change needs a restart). The broker now admits a call only when the manifest declares the tool (`not_in_manifest`), the policy allows it (`blocked_by_policy`) and the viewer has allowed the server for the page (`approval_required` until asked, `not_in_manifest` once declined); a tool that does not declare `readOnlyHint: true` also needs a one-shot approval of that exact call (`POST .../mcp/approve`, two minutes, bound to viewer, document, server, tool and input hash, spent by the call). A read's result is cached per viewer, document and call with the runtime's `cache: {staleTime, gcTime, refresh}` or `false` (at most 7 days; a served result carries `cache: {storedAt, revalidating}`; writes are never cached), and the cache is dropped when the viewer revokes or declines the server, loses the document, or a call is denied. New routes under `/api/v1/artifacts/{document_id}/`, all for the web session only: `GET`/`POST permissions` and `DELETE permissions/{scope}` (state, grant, deny, forget), `POST mcp/approve`, `mcp/tools`, `mcp/describe`, `mcp/invalidate`, and `POST artifact/publish` `{html, base_revision}`, which writes the page as a new version as the viewer when the page declares `artifact` and the viewer can edit (`not_declared`, `not_writer`, `conflict` naming the live version, `invalid_content`, `too_large`), keeping the manifest. Visitors without a session (a public link, an unclaimed invite) get nothing. New tables `artifact_capabilities`, `artifact_consents`, `artifact_approvals` and `artifact_call_cache` (migration `028_artifact_manifests.sql`). Code: `extensions/web/admin/platform/src/artifacts/`, `extensions/mcp/documents/src/server/live_pages.rs`; described in `docs/drive.md` (Live pages); contract test `tests/contract/admin/src/artifacts_broker/`.
- **Live Drive pages can run an MCP tool as the person viewing them.** `POST /api/v1/artifacts/{document_id}/mcp/call` with `{server, tool, input}` runs the tool through this instance's own MCP proxy (`/api/v1/mcp/{server}/mcp` on the API's internal URL) with the viewer's own web session as the bearer, so the server's scopes and access rules, the tool's `access:` block and a connector's per-user OAuth decide exactly as they do for that person's agent; the page never holds a credential. It takes only the web login's browser-session cookie from this site's own pages (a request with an `Authorization` header is refused, so no agent, bridge or `ui` bearer runs a page's tools), checks the viewer's `view` on the document (404 otherwise, as in Drive) and that the server is declared and enabled, and answers the tool result as core shapes it or an error with a stable `error_key` (`blocked_by_policy`, `server_not_connected`, `server_unavailable`, `tool_error`, `bad_request`, plus `reauth`, `cross_site`, `not_found` and `internal` for the viewer's own request; `needs_reauth` has no source yet, because core's proxy answers a connector grant that needs signing in again as an unavailable server). Every call with a well-formed request leaves one row in the new table `artifact_tool_calls` (viewer, document, server, tool, outcome, duration; never the input or the result; migration `027_artifact_tool_calls.sql`). This is the broker the live-artifact runtime and the Drive shell are built on; the page's capability manifest and the viewer's consent come next. Code: `extensions/web/admin/platform/src/artifacts/`; described in `docs/drive.md` (Live pages); contract test `tests/contract/admin/src/artifacts_broker/`.
- **One device-link approval also opens the person's UI session.** When a client adds a `person_ui` client's PKCE request to `/bridge-auth/device-link` (`client_id`, `redirect_uri`, `scope`, `code_challenge`, `code_challenge_method`), approval writes it onto the exchange code in the `ui_*` columns of `bridge_exchange_codes`, so core 0.86's `POST /v1/auth/bridge/session-pat` returns a `ui_code` next to the device key and DynWork no longer needs `/authorize` and its consent page for the person's session. The page repeats core's `check_ui_request` with core's own client lookup and redirect matching (a declared and active `person_ui` client, a redirect registered for it, an S256 challenge, only scopes the client declares) and refuses the link with a 400 page naming the reason, or a 403 when the session is not a browser sign-in read from the cookie; a request carrying only some of the five fields is refused too, never downgraded to a plain code. The UI session starts from the cookie's `auth_time`, not the click; a sign-in older than a day, or one with no `auth_time`, is first sent to `/admin/auth/entra/start?max_age=86399` and back to the same page. Core's own `issue_device_link_code` is not used because its `OAuthRepository` needs the deployment's at-rest pepper; issuing needs none. Without the five fields the page behaves as before. Code: `extensions/web/admin/platform/src/handlers/ssr/ssr_bridge_device_link_ui.rs`, `extensions/web/shared/admin-core/src/repositories/bridge/exchange_codes.rs` (`issue_device_link_code`); `CookieSession` carries `auth_time` and `browser_sign_in`, and `UserContext` carries `browser_sign_in_at` (the sign-in time of a browser sign-in, `None` for any other session).
- **A device link retires the device key it replaces.** `replaces=<key_prefix>` on the device link (`sp-live-` and 12 hex, the part of the PAT before the dot: not secret, and all a device knows of its key, since core's `session-pat` returns no key id) revokes that key on approval when it is an unrevoked `device` key of the approving person (`extensions/web/shared/admin-core/src/repositories/bridge/device_keys.rs`); a `user` key, another person's key or an unknown prefix is left alone and is not an error. Each link mints a new device key and core's key revocation route is for admins only, so without this a person's re-linked devices piled up.
- **DynWork desktop UI client.** `services/identity/dynwork-desktop.yaml` declares the public OAuth client `dynwork-desktop` with core 0.84's `person_ui: true`: authorization code + PKCE and refresh only, no secret, scope `user`, redirect `http://127.0.0.1/oauth/callback` (core matches a loopback redirect on any port with the same path, RFC 8252 §7.3). Its sign-in mints a UI session, a 300-second `ui`-audience token that only the documents, folders and uploads routes accept, as the person, for at most 12 hours. The client's owner is the service account `dynwork-desktop@service.invalid`, declared in the same file.
- **The Drive's comment threads draw Markdown.** A comment body in the workspace's comments pane (documents and every other format) now shows bold, italic, bullet and numbered lists, inline code, fenced code and `https` links instead of the raw characters; the Markdown reader is `storage/files/js/workspace/doc/markdown.js` and builds DOM nodes from a fixed element set with text only, so raw HTML, `javascript:` and `http:` links stay as typed. A mention (`@[Name](user:id)`, or `@name@example.com`) stays one chip, and the dots and underscores inside an email never turn into emphasis. The desktop's reply "Dynwork picked this up." shows as a small system line instead of a comment. The composer is unchanged. Without this, a comment an agent writes in Markdown showed its asterisks and backticks.

### Changed

- **The web console wears the governance redesign v1, the same visual system as DynWork Desktop 0.10.** `/admin`, `/drive`, sign-in, the device link and the public front page take Elena Soler's design without any route, handler or page structure changing: the tokens (`storage/files/css/admin/01-tokens-*.css`) carry her values (Midnight `#050543`, violet `#951CF3`/`#7B00DC`, mist background `#EDEDED`, lines `#ECEBF0`/`#DAD9E0`, ok/warn/err with tinted backgrounds, Readex Pro, radii 9/12/14/16, pill buttons), in parity with `@dynwork/ui` `tokens.json` except for documented differences; the shell is a 236 px sidebar on mist with pill navigation, brand with mark and subtitle, a footer with the person and the version, the main panel as a card and a pill search with ⌘K; and the shared components (`05-`–`08-`) are restyled once for every page. Grey and green used as text are darkened to reach WCAG AA (the label grey `#8E8DA3` becomes `#696880` as text, the front page's green text `#16704C`); axe reports no violation on the console and the front page at 1440 and 390 px. Page stylesheets no longer carry any fixed visual value: what they wrote by hand moved to tokens. The chart legend is now real 24 px buttons (`sp-chart-tooltip.js`) instead of `li role=button`. The shell switches to its narrow layout below 860 px, as the mockup draws it; components keep their 48 rem breakpoints. No migration and nothing to configure; a white-label theme still moves the whole console by reassigning the tokens.

- **Built against core `next` at `7a72c299a3` for admin-bound key purposes.** The `[patch.crates-io]` blocks of both workspaces are active again and `bridge/CORE_REF` names `7a72c299a35c2a2426ebc710a83b87375f91f02e`, the newest core `next` commit whose CI passed; the pins stay at 0.88.0, which core `next` still declares. Core adds `security.api_keys.issuable_purposes` to the profile (patterns such as `farm:*` and `workflow:*:write`; empty by default, which admits none), an optional `purpose` on `POST /api/v1/admin/api-keys` and `--purpose` on `admin users api-key issue`, so an administrator can bind a caller purpose to a service account's key; `docs/profile.schema.json` carries the new field. Deploying it: core's users migration `036_api_key_issued_by` runs at startup and adds the nullable `user_api_keys.issued_by` column; it is not a breaking migration, so a 0.88.0 image still serves the migrated schema. An instance that wants service accounts to reach connectors through the broker must list the purposes in `security.api_keys.issuable_purposes` and reissue the account's key with a purpose. The blocks go back to commented once the core release that carries the change is pinned.

- **Core 0.88.0 from crates.io instead of core `next`.** Every `systemprompt*` pin moves to 0.88.0 (`scripts/sync-core-version.sh 0.88.0`), `bridge/CORE_REF` is `v0.88.0` again and the `[patch.crates-io]` blocks of both workspaces are commented out, so the image builds from the published crates. Deploying it: core's migration `022_mcp_event_keys` runs at startup (it keys the events published before `event_key` existed). The `client_credentials` grant is now issued only to a client that authenticates with a secret and registered `client_credentials` among its grant types; any other client gets `400 unauthorized_client`, so a machine client of an instance must have the grant registered before the upgrade. Core also stops serving the content link analytics reads (`GET /api/v1/content/links`, `/links/{link_id}/performance`, `/links/{link_id}/clicks`, `/links/campaigns/{campaign_id}/performance`, `/links/journey`) to anyone but an admin, refuses an event stream to a caller whose account is inactive or whose session is revoked, and caps a service account's streams at `mcp_events.max_streams_per_service_account` (256), which `docs/profile.schema.json` now carries. The contract tests' `McpHopIdentity` literals gain core's new `credential_exp`. With `crypto-bigint` 0.5 out of every lockfile since jsonwebtoken 12, the RUSTSEC-2026-0387 ignore leaves `deny.toml` and `.cargo/audit.toml`, as it left core's.
- **pgvector is now required.** The Brain's schema starts with `CREATE EXTENSION IF NOT EXISTS vector`, so every Postgres this binary installs onto must ship pgvector. Where `vector` is not a trusted extension (the CNPG image of a managed cluster) the operator must create it before the upgrade, for example with the `systemprompt` chart's `postgresql.internal.extensions.vector.enabled: true` (chart 1.2.8); a superuser install (local Docker, CI) needs nothing. The CI Postgres services of `gates.yml`, `coverage.yml` and `release.yml` move from `postgres:18` to `pgvector/pgvector:pg18` (the shared CI manifest is re-recorded; the sibling repository needs the same change).
- **A connector that must be signed in again asks the live page to reconnect instead of looking like an outage.** Core maps any connector accessor answer but 404 to an unavailable server (`503 service_not_running`), so a grant the provider refused to refresh reached pages as `server_unavailable`. The accessor (`/api/public/connectors/{provider}/token`) now answers 404 for a grant that must be connected again (a refused refresh, or a grant flagged for reconnection), which core reports as `409 provider_not_connected`; the artifacts broker reads that key and answers `needs_reauth` (409, not retryable), lists the server with `authStatus: needs_reauth`, and the viewer shell's status line offers Reconnect, linking to `/admin/connectors`. A server that was never connected is the same 409 from core, so it is `needs_reauth` too. A real outage stays `server_unavailable`. This is our workaround on the extension's side, agreed with Ed on 24-11. Code: `extensions/web/admin/platform/src/handlers/connector_auth/token.rs`, `extensions/web/admin/platform/src/artifacts/answer.rs`, `storage/files/js/workspace/live/labels.js`; tests `tests/contract/admin/src/artifacts_broker/reconnect.rs`, `tests/integration/admin-config/src/portal_e2e.rs`, `tests/bridge/live-shell.test.mjs`.
- **systemprompt-core 0.84.0, built from core `next` (`092f75529f`).** Every `systemprompt*` requirement in `Cargo.toml` and `tests/Cargo.toml` moves from 0.82.0 to 0.84.0. 0.84.0 is not on crates.io yet, so `[patch.crates-io]` is active in both workspaces and `bridge/CORE_REF` pins `092f75529f3bb9415e7f005b76c4a45524cf95dc`; when 0.84.0 is published the block is commented again and `CORE_REF` names `v0.84.0`. Source changes for 0.84.0's breaking list: the dynwork-relay mobile token sets `ui_session: false` and `auth_time: None`; a file an MCP server keeps in the document store (`extensions/mcp/shared/src/files`) is now attributed through core's own `request_author`, so it records the agent and OAuth client, and a conversation id the caller does not own refuses the write as `unknown_context` exactly as core's `documents_*` tools do (before, any id was stored); it sends no `message`. Core 0.84.0 adds migrations files `043`–`045` and oauth `025`. Operators: `files.documents.renderedHtml.remoteAssets` is refused at load from 0.84.0; replace it with `remoteOrigins` or delete it. Core 0.83.0 (in the same move) changes only the AI provider surface: `ProviderClient` streams canonical events, `AiRequest` and `GenerationParams` carry `reasoning`, and `AiContentPart` gains `ToolUse`, `ToolResult` and `Thinking`; this repo implements no provider, matches on neither enum and builds both of its `AiRequest`s through `AiRequest::builder`.
- **systemprompt-core 0.85.0.** Every `systemprompt*` requirement in `Cargo.toml` and `tests/Cargo.toml` moves from 0.84.0 to 0.85.0 and resolves from crates.io. The `[patch.crates-io]` blocks are commented out in both workspaces and `bridge/CORE_REF` names `v0.85.0`, which the path dependencies of `bridge/` and `tests/unit/bridge` build against. Source changes for 0.85.0's breaking list: the developer login (`/admin/auth/dev/login`) passes `mint_browser_session` the moment its one-shot code was redeemed as the sign-in time; the Entra ID provider reads the `id_token` `auth_time` claim into `ExternalIdentity::authenticated_at` (core dates a sign-in that asserts none at the return), and honours `SsoReauth` by sending `prompt=login` in place of `prompt=select_account` and `max_age` when asked; the Entra start routes accept `prompt` and `max_age` and hand them to `SsoDriver::start` as core's own `/sso/{id}/start` does. Test tokens minted with `browser_session` now state an `auth_time`. Core 0.85.0 adds oauth migrations `026` (DDL only) and `027` (`oauth_consents`). Operators: `security.ui_session` (`access_ttl_secs`, `absolute_secs`, `step_up_max_age_secs`) and `security.authorize.silent_native_clients` are new optional profile blocks whose defaults keep today's behaviour; `POST /api/v1/core/oauth/authorize` requires a same-origin `Origin`; `/api/v1/core/oauth/consent` is gone; the passkey pages work again from a browser; a UI session open across the upgrade restarts its absolute cap from the upgrade once. `docs/profile.schema.json` is regenerated when the lockfiles resolve 0.85.0 from crates.io.
- **An attended agent may replace the whole content of a document it created.** The `dynapps-document-classes` policy now also allows `replace_content` on a direct call when the agent is attended, targets a document it created itself and may edit it under its class (the same conditions as sharing). Core 0.84's `documents_edit` with `content_blob_ref` counts a whole-file rewrite as `replace_content`, so DynWork can rewrite a scripted HTML page it made without losing its scripts. On core 0.83 and earlier, `set_html` on an HTML document also counts as `replace_content` and the sanitiser silently strips its scripts and styles; only 0.84 refuses an edit the sanitiser would alter. The Drive-sync and live-checkpoint rule is unchanged.
- **`deny.toml` states the real reach of RUSTSEC-2026-0555.** `chrono-tz` is a direct dependency of `systemprompt-web-admin-core` (`viewer_tz.rs`), not only a transitive one through core, so the ignore names that use and its own exit condition.
- **systemprompt-core 0.86.1.** Every `systemprompt*` requirement in `Cargo.toml` and `tests/Cargo.toml` moves from 0.85.0 to 0.86.1, and `bridge/CORE_REF` names `v0.86.1`, which the path dependencies of `bridge/` and `tests/unit/bridge` build against. None of 0.86.0's breaking changes (the device-link and well-known response fields, `NotificationEvent.actor_is_system`, `ShutdownConfig` on the service reconciler, the CLI disk-log helpers moving to `systemprompt_models::path_confine::logs`, `WhoamiResponse.attributes`, `ManagedMcpServer.toolsets`, the new `GrantEventKind` variants and the documents external-sharing surface) reaches code in this repository, so no source changes accompany the move. 0.86.1 compiles the runtime's `brain` toolset id only with the `brain` feature, which this repository's builds leave off.
- **Core 0.87.0.** Every `systemprompt*` requirement in `Cargo.toml` and `tests/Cargo.toml` moves to 0.87.0, and `bridge/CORE_REF` names `v0.87.0`. Core 0.87.0 fixes Allow and Deny on the OAuth consent page, which answered `403` from a browser since 0.85.0, stores text and JSON carrying a NUL instead of failing the write, and holds a refused bundle source back alone instead of falling the whole composition back. A connector whose token accessor answers `401` is now `409` `needs_reauth` naming the server, instead of `503` `service_not_running`.

- **The Farm pages are open to every signed-in person.** The non-admin gate lets `/admin/farm` and `/admin/farm/*` through and the sidebar shows the Farm group to everyone; the handlers no longer require a console admin. The dashboard says how far the viewer reads and adds a "By person" table (tasks, failures and cost of the period by who launched them).

### Fixed

- **The notification bell shows what a notification says, whatever its kind, and never calls anybody "Someone".** Core 0.88 removed `actor_display` and `excerpt` from the feed and gave every notification a `title` and a `body` (`notifications` migration 004), to be rendered as they are, with the actor's name resolved from the directory. The bell was never migrated: it read two fields that no longer exist, so every line came out as `actor_display ?? 'Someone'` followed by the raw kind for any kind it had no sentence for, and the second line was always empty. In production a farm task's failure read "Someone farm.task.failed · Needs you" instead of "AT-000546 failed / timeout", and a reported issue "Someone issue.reported", with its title nowhere. A line is now the notification's own `title` when it carries one — which is every notice a source declared in `services/config/notices.yaml`, and every `issue.reported` — with its `body` beneath it, and only a notification with no words of its own is worded from its kind, as the Drive's own mentions, shares and stream items are. The actor is named only when `/drive/people` can name them, with their agent said as theirs, and left out of the sentence otherwise ("Shared a document with you"); it is never put in front of a notice that wrote its own words, because a notice an external system sent is attributed to the account this instance records it under, not to a person who acted — in production that account is the platform's owner, so naming it would name the wrong person. The link stays the one the platform put on the notification (`action.open_url`, a document or a comment); a subject this instance has no page for is shown without a link rather than sent to a guessed route. The attention label says what it means, "Agent can handle it" rather than "For your agent", which read as though an agent had sent it, with the reason on its tooltip. The wording is one module, `storage/files/js/services/notification-text.js`, shared by the panel and by the live `notification.created` event, with no branch per source or per kind. Code: `storage/files/js/services/notification-bell.js`, `storage/files/admin/partials/components/notification-bell.hbs` (which now carries `data-people-api`), `storage/files/css/admin/05-notification-bell.css`; tests `tests/bridge/notification-text.test.mjs`, written against the payloads production serves.

- **A declared notice reaches the inbox it was addressed to; until now every one of them was dropped after the gate took it in.** A notification is delivered only when a visibility provider says its reader may see each subject the event names, and a subject whose kind no provider claims is withheld from everybody (`no_visibility_provider` in `notification_delivery_failures`). The platform provides `document`, `folder`, `comment` and `issue_report`; the subjects a declared notice names (`run` and `routine` for the Agent Farm, a ticket or a pipeline for whatever source is declared next) belong to the sending system, not to this instance, so every notice carrying one was recorded in the outbox and then dropped silently — in production, the Agent Farm's `farm.task.failed` and `farm.task.finished` arrived, claimed their keys and reached nobody. The `notices` extension now provides visibility for exactly the kinds `services/config/notices.yaml` names (`NoticesConfig::subject_kinds`, `extensions/notices/src/visibility.rs`), and answers it from the gate's own record: the new table `inbound_notice_subjects` (migration `001_notice_subjects.sql`) keeps what each notice was about and for whom, written in the transaction that records the notice and swept with its key after the source's `remember_hours`. The person the sender named sees the notice with the channel's `title` and `body`; anybody else is `hidden`, and a kind no channel declares stays `no_visibility_provider`, as it should. A new source, or a new subject on a channel, is covered by declaring it — there is nothing per kind in code. Tests: `tests/integration/notices` (a signed delivery through the real gate, its fact routed by core's real pipeline into the inbox), `tests/unit/notices/src/visibility.rs`.

- **The Conversations page no longer reads the message log** (production, 2026-12-15). The page's one statement (`page.sql`) titled every row with `conversation_title`, whose last fallback parses the opening prompt out of `ai_request_messages` (16 GB of the 28 GB database); with a search term it did so for every conversation in the filtered set, it detected compaction resumes the same way, and each row's turn sparkline re-read the request log through the `conversation_requests` view. Those statements ran 10 to 189 seconds, stacked up and starved the 20-connection pool. The listing now titles a row with the new `conversation_list_title` (the harness's generated title, the conversation's name, then the judge's title, else `Conversation <id>…`), never the opening prompt, and reads whether a conversation resumes another from the new `conversation_facts.opens_as_continuation` column, which `refresh_conversation_facts` sets once, while the raw messages exist, and draws the sparkline from the new `conversation_facts.recent_turn_tokens` (the last 24 turns, written by the same refresh); the full title stays on the detail page. Migration 031 (`031_conversation_list_reads.sql`, web extension) adds both columns, rewriting no row, and two indexes for the page's default set and its continuation lookup (`idx_conversation_facts_turns_last_at`, `idx_conversation_facts_user_client`). Both fill in as each conversation is next rolled up; until then an older conversation shows no continuation link and an empty sparkline, and `conversation_rollup -p all=true` fills every row at once. Totals stay exact: they are sums over `conversation_facts` only. `page.sql` leaves `scripts/ledger-reads-baseline.txt`. Code: `extensions/web/schema/45_conversation_facts.sql`, `extensions/web/admin/analytics/src/repositories/analysis/conversations/page.sql`; tests `tests/integration/admin-core/src/conversation_facts_list.rs`, which also runs the page while `ai_request_messages` is exclusively locked.

- **The conversation rollup takes its pending window in batches, so a window too large to finish stops blocking it for ever.** `conversation_rollup` ran `refresh_conversation_facts_pending()` as a single transaction under a 50-second `statement_timeout`: a run cancelled by that timeout rolled the watermark back together with its work, so the next tick retried the same window — by then a minute wider — and the job never recovered on its own. On a busy instance that is hours of repeated half-aggregations a minute apart, and the write load fills the Postgres disk. The schema gains `refresh_conversation_facts_batch(max_seconds)` (`extensions/web/schema/45_conversation_facts.sql`), which takes at most `max_seconds` of the pending window, commits the cut it reached as the new watermark and returns the fact rows it wrote, or NULL when less than a second is pending; the job now calls it in batches of five minutes of window, each its own transaction with a 15-second timeout, until the window is caught up or the tick's budget is spent. A cancelled batch therefore loses only itself, the batches before it stand, and the next call resumes from the last committed cut; a batch cancelled by the timeout halves the window the next one asks for, down to 15 seconds, so a dense period is cut to a size that fits instead of stalling the rollup. `refresh_conversation_facts_pending()` remains as the whole-window form for a rebuild by hand, and `-p all=true` is unchanged (one transaction, fifteen minutes). No migration: the function is declarative and `CREATE OR REPLACE` on boot. Code: `extensions/web/jobs/src/conversation_rollup.rs`; tests `tests/integration/web/src/conversation_rollup_batches.rs`.

- **The Farm console's Credentials page lists everybody's credentials only for a tenant admin.** farm-api (MR !138) stopped listing other people's personal credentials by default, whatever the caller's level: a tenant admin now asks for them with `owner=all`, and `GET /whoami` says whether the caller may (`credentials_all`). The console reads it from whoami and sends `owner=all` on `/credentials` (the Credentials page and the dashboard count) only when it is `true`; everybody else, the owner of the tenant and a department lead included, sees their own and the team's shared ones. The credential lists no longer send `view=members`: a person's credentials are no department's (farm-api ignores it there). An older farm-api without `credentials_all` reads as `false`. Code: `extensions/web/admin/agent-farm/src/client/mod.rs`, `models.rs`; test `tests/unit/web/src/farm/viewer.rs` (`only_a_viewer_the_farm_lets_lists_everybodys_credentials`).

- **Dependencies past four new RustSec advisories.** `serde_json` 1.0.154 → 1.0.157 (RUSTSEC-2026-0650: parsing a `Value` from untrusted input could overflow the stack; RUSTSEC-2026-0649: a `RawValue` deserialized from a map skipped JSON validation; RUSTSEC-2026-0659: a `bool` map key could yield a non-UTF-8 error message) and `p521` 0.14.0 → 0.14.1 with `ecdsa` 0.17.0 → 0.17.1 (RUSTSEC-2026-0662: private keys could leak through the digest/prehash signing APIs; both old versions are yanked), in `Cargo.lock`, `tests/Cargo.lock` and `bridge/Cargo.lock` (`serde_json` only, the bridge has no `p521`). `cargo deny` failed every pull request on these advisories. `tests/Cargo.lock` also catches up with its manifests: the routines integration tests' `agent-farm` dependency, and `tempfile` back on the `getrandom` it requires.

- **A proxy instance whose token accessor fails answers `503 unavailable`, no longer `403 forbidden`.** When the instance's own identity accessor (`/api/public/identity/<server>/token`) answered a 5xx while core read the person's token for the source (live, 2026-12-01 in `dynapps-es-sp`: its database restarted out of memory), the Brain turned core's `ExternalAuthUnavailable` into a refusal, and DynWork told the person "You need more access to do this" for a call that worked a minute later. Now an accessor answer in the 500s is `SourceFault::Unavailable` (`503 unavailable` over REST, unavailable in the `brain` tools); a 4xx of the accessor, an empty token and an account not connected stay `403 forbidden`. Core gives no status field, so `classify` (`extensions/dynbrain/src/brain/proxy/source.rs`) matches the start of the message `token accessor returned status 5`, with a `// Why:` comment. Native mode is unchanged. No migration and nothing to configure. Tests: `tests/unit/dynbrain/src/proxy.rs`, `tests/integration/dynbrain/src/proxy.rs` (`accessor`).

- **A proxied `POST /api/dynbrain/v1/articles/tree` no longer fails at the source.** In proxy mode the nodes of a tree were forwarded with `"front_matter": null` and `"metadata": null` (and `"markdown": null`) for every field the person left out, and the source's `create_tree` tool refuses a `null` where it wants an object (`Invalid arguments for tool 'docs_create_tree'`), so DynWork's tree creation and the agent's `brain_create_tree` failed while `POST /articles` worked. `NewNode` (`extensions/dynbrain/src/brain/args.rs`) now leaves out the optional fields a node does not carry, so the source gets only `title`, `markdown` and `children`. A `null` inside a node's `metadata` still goes through, because it clears a property on purpose. Native mode is unchanged. No migration and nothing to configure; tests `tests/unit/dynbrain/src/proxy.rs` (`a_tree_sends_no_empty_field_inside_its_nodes`) and `tests/integration/dynbrain/src/proxy.rs` (`a_tree_reaches_the_source_with_only_the_fields_the_nodes_carry`).

- **The Connectors page no longer offers servers access control closes to the person.** A connection's
  `entitled` used to mean only an active account whose roles cover the connector's session scopes, so a person saw
  «Connect» (or «Connected») for an MCP server whose `mcp_server/<id>` rules in `services/access-control/rules.yaml`
  deny them, and could run its OAuth, while the bridge manifest and the gateway refused it. `entitled` now also takes
  the same access-control decision the manifest applies (roles, groups, the user and every other subject dimension
  except `connector`, whose provider reads the connection snapshot itself and would recurse). The Connectors page,
  `GET /api/public/account/connections` (and the disconnect and test answers) and `GET /api/public/bridge/whoami` list
  only entitled connections, and the connector start, callback and broker token refuse a server the person is not
  entitled to (`403`, «This connector is not open to your account»). A rule of type `connector` on an `mcp_server`
  matches no one when entitlement is computed. Code:
  `extensions/web/admin/platform/src/services/connector_accounts.rs`,
  `extensions/web/shared/admin-core/src/authz/catalog.rs` (`CatalogAccess::for_connections`); tests
  `tests/integration/admin-config/src/connector_entitlement.rs`, `tests/contract/admin/src/connector_entitlement_contract.rs`.
- **The `brain` MCP server's grants are documented.** An instance with S3 file storage must grant `storage` to `brain`
  (`services/mcp/brain.yaml`), as it does to `documents`: without it the server exits at startup and core aborts the
  whole boot, which the local-storage smoke boot does not show. Proxy mode also needs
  `custom:mcp_credential_broker_secret`. See `extensions/mcp/brain/README.md`.
- **A refused source is reported as a refusal.** Core 0.87.0 holds a source it cannot fetch or verify back on its previous bundle while the others advance, and an import can then answer `changed: false`. `POST /api/public/admin/sync/sources/refresh` relays core's `refused` and `provenance`, the activity row and the Import dialog name each refused source and its reason, and the Sources table on `/admin/sync` marks the source **refused**. A refusal record that cannot be read shows as **refusal unknown**.
- **The kit workflow fails on a refused import.** `deploy/kit/.github/workflows/publish-bundle.yml` prints each refused source and reason and fails, also when the whole composition fell back or the call itself failed, instead of printing "unchanged". Copy the workflow into each kit repository to pick it up.
- **SSO (Entra ID):** the sign-in no longer fails with AADSTS90023 when a re-authentication asks for a
  `max_age` Entra does not accept. Entra takes only 1 to 86399 seconds, so
  `extensions/web/admin/identity/src/sso/entra_oidc/authorize.rs` lowers a larger one (a step-up window
  of seven days, `security.ui_session.step_up_max_age_secs: 604800`) to 86399, which a recent enough
  sign-in satisfies too, and drops `max_age=0`, which `prompt=login` already covers. Until now a DynWork
  step-up on a production that sets a long step-up window stopped at an Entra error page.

### Removed

- **The dead `dynapps-drive-sync-saves` agent policy.** `extensions/web/admin/governance/src/document_agent_policy.rs` (`DriveSyncSavesPolicy`, `allows`) and its unit test are gone, together with the `pub mod document_agent_policy;` line in `systemprompt-web-admin-governance`. Since `dynapps-document-classes` registered, core applied only the first policy by name and ignored this one, so it logged "More than one agent access policy is registered; only the first by name applies" at every startup and never decided anything; that warning is gone. There is no behaviour change: `dynapps-document-classes` already allows `replace_content` and `trash` on the Drive sync channel wherever the document class lets the agent edit, which is the intended rule. Its tests cover both, and now also check that the sync channels get no other capability.
### Breaking

- **The Farm console reads farm-api as the person looking, not with a service credential.** Every `/admin/farm/*` request signs, for whoever is viewing, the same short-lived identity token the gateway already signs for the external MCP server farm-api trusts (`identity_token::issue`, now in `systemprompt-web-admin-core` and shared with `/api/public/identity/<server>/token`), and farm-api decides what that token reads: the owner of a tenant all of it, a department lead their people (the lists ask for `view=members` when `whoami` says `reads: department`), anyone else their own runs and those of the shared agents they are in. `services/web/config/farm.yaml` drops `token_secret` (a file that still names it no longer parses, and the console then has no farm) and gains `identity_server` (default `dynapps-farm`); the `farm_api_token` secret is no longer read. Someone not entitled to that MCP server (`mcp_server/<id>` in the access rules) gets the page with the reason in its "could not be loaded" notice and nothing is read. systemprompt's cost and conversation are read only for tasks farm-api returned to the viewer, and only for the account the task ran as (`run_as`): a gateway or Claude Code session id that belongs to another account adds up to nothing, and a task without `run_as` shows no cost. The console has no farm (and logs why) when `api_url` and the endpoint of `identity_server` do not share an origin, because the token is minted for that endpoint and sent to `api_url`. Being a systemprompt admin grants nothing in the farm: an admin sees in the console only what farm-api lets them see as a person.
- **`identity_token::issue` checks the login session.** It now takes the session id and signs nothing unless that session is this user's, not revoked and not expired, and the account is `active`. The gateway accessor already checked this before calling it; the console now gets the same check. `Issuer::issuer` is renamed `Issuer::iss` (the JWT claim it fills). `is_live_session` moves to `systemprompt-web-admin-core` (`repositories::principal::session`) and is re-exported where it was.

## 0.85.0 — 2026-11-19

### Added

- **Groups in the identity token for external MCP servers.** The per-call JWT the gateway signs for an identity-backed external MCP server (`/api/public/identity/<server>/token`, `docs/EXTERNAL-MCP-IDENTITY.md`) now carries a `groups` claim: the ids of the groups the caller belongs to at that moment, sorted, or `["unassigned"]` for someone in no group. A server can now grant different rights to different groups without keeping its own list of people. The claim is additive; servers that ignore unknown claims see no change. Code: `extensions/web/admin/platform/src/services/identity_token.rs` (`Caller`, `IdentityClaims::groups`).
- **Microsoft 365 MCP server.** The internal `microsoft-365` server (`extensions/mcp/microsoft-365`, binary `systemprompt-mcp-microsoft-365`) serves Microsoft Graph to each signed-in person as themselves: mail, calendar, contacts, To Do, OneDrive, SharePoint, Teams, chats, presence, meetings, Planner, OneNote, groups, users and search, in 147 tools named and annotated as the Belgian `dynapps-365` server's (`d365_*`), with four annotations stricter on purpose. Each person connects their own account on `/admin/connectors` through the new `entra` connector (`client_secret_post`, delegated permissions only), and every call takes that person's Graph token from the connector broker. An installation needs one Web app registration in Entra with the redirect `/api/public/connectors/microsoft-365/callback` and the secrets `microsoft_365_client_id` and `microsoft_365_client_secret`, plus `microsoft_365_tenant` (one tenant id, dedicated mode) or `microsoft_365_allowed_tenants` (shared mode). `services/mcp/microsoft-365.yaml` ships with `enabled: false`. Setup and governance: `docs/integrations/microsoft-365.md`.
- **Cloud chats for DynWork.** The new `dynwork-chats` extension keeps a person's DynWork chats on the instance, so a chat started on the phone runs without a desktop and shows on the desktop's Chats view, and the other way round. It serves `/api/dynwork/chats/v1` to the desktop and the mobile tokens: `models` (the models this person may use, computed as Dynwork Desktop computes them), `changes?since=` (the change feed), `PUT`/`DELETE threads/{id}` with `If-Match`, `messages`, `prompt`, `interrupt` and `log` (SSE, replay from a seq and follow). Replies run in process on the instance's `AiService` as the caller: they are audited in `ai_requests` and a model the caller may not use is refused with 403 `model_not_allowed`, but they do not pass the gateway's quota and rate windows, guards or safety scanners yet (those sit on the gateway's HTTP routes). Until they do, a person may have at most 3 replies running at once (a fourth prompt is 429 `too_many_replies`), a model that sends nothing for 120 s ends its reply as failed (`provider.timeout`), and a model error reaches the client as a fixed message per kind, never the provider's text. A `/log` stream ends when its token expires and, for a phone, within a 15 s heartbeat of the device being revoked. Every committed change publishes a `chats` hint through the DynWork relay. New tables `dynwork_chat_threads`, `dynwork_chat_messages`, `dynwork_chat_events` and the sequence `dynwork_chat_change_seq` come with the migration.
- **Chats retention job.** `dynwork_chats_retention` in `services/scheduler/config.yaml` deletes threads idle for `inactive_days`, read from the optional `services/config/dynwork-chats.yaml` (keys `inactive_days`, at least 1, and `web_search_per_thread`, read but not used yet). Without that file or key no thread is deleted. Every run, with or without the key, also prunes the events of replies finished more than 24 h earlier from `dynwork_chat_events` (the messages keep the text), so the event log no longer grows forever. A deployment whose `services/` replaces the product's tree has to add the scheduler entry itself.

### Changed

- **An attended agent may share a document it created.** The `dynapps-document-classes` agent policy (`extensions/web/admin/platform/src/document_class/policy.rs`) now allows core's `share` capability when the agent is attended (its token's `interaction` is `interactive`), calls directly rather than through the Drive sync or a live checkpoint, targets a document rather than a folder, created that document itself, and may edit it under its class. Until now `documents_share` refused every agent, so DynWork could not share a page it had just made for the person in the session. Core records the creator from the same signed claims on its MCP tools and on its REST create and import routes, so a page DynWork uploads counts as its agent's own. The policy cannot see the grantee or the level; core still refuses a level above the person's own. Core checks the same capability to revoke one grant, decide access requests and delete another person's comment, so those open on that document too. Transferring ownership, revoking every grant (`administer`) and sharing by mention (`mention_grant`) stay denied. `ClassChain` gains a `document` field (false for a folder).

## 0.84.0 — 2026-11-17

### Added

- **Farm console.** `systemprompt-web-admin-agent-farm` serves read-only Farm pages under `/admin/farm` (dashboard, tenants, tasks and one task with its systemprompt calls, cost and conversation, agents, schedules, credential metadata, cost) over the Dynapps farm-api. `services/web/config/farm.yaml` names farm-api's URL (empty here: no farm) and the secrets-store key of its platform-read token (default `farm_api_token`), read on every call. The `dynapps-farm` MCP server (external, signed identity) is declared, bound to the `dynapps-farm` plugin and open to the new `farm-pilot` group.

### Removed

- **The agent farm leaves this instance.** The `systemprompt-web-admin-farm` crate, the `agent-farm` MCP server (`systemprompt-mcp-agent-farm`) and the `systemprompt-farm-worker` binary are gone, with everything that only served them: the `/admin/farm` console and its sidebar group, templates, CSS and page scripts; the `/admin/api/farm`, `/api/public/admin/agent-farm`, `/api/public/agent-farm` and `/api/public/agent-farm-worker` routes; the farm runner service and boot seed; the `farm_scheduled_run` job and its scheduler entry; the `farm_tool_allowlist` stage of the governance hook; the shared `agent_run_facts` repository the MCP server read; `services/mcp/agent-farm.yaml`, `services/web/config/agent-farms.yaml`, the `agent-farm` artifact, the `dynapps-engineering` plugin and marketplace, the `agent_farm_runs` skill and their access rules; the two farm documentation pages; `demo/agent-farm`; the binary copies in the Dockerfile and `CI_SERVER_BINS`; and the tests that exercised them. The `dynapps-farm` plugin and its `dynapps_agent_farm` launcher skill (vendored from `indawsodoo/ai-claude-farm`) stay.
- **No data is dropped.** `schema/52_agent_farm.sql` and the farm migrations stay declared, so an established database keeps its `agent_farm*` and `clients` tables and rows untouched, and a fresh install still matches an upgraded one (the schema-upgrade ladder). Retiring those tables is a separate, deliberate migration.
- The inert `dynapps-agent-farm` kit: its `deploy/kit/known-kits.json` entry, its marketplace rule and `scripts/setup-local-kit-source.py`.

## 0.83.0 — 2026-11-17

### Added

- **DynWork routines sync through Governance.** The new `extensions/dynwork-routines` extension makes Governance the source of truth for each person's DynWork routines, so they follow the person across computers. `/api/dynwork/routines/v1` checks the same desktop credential as the relay: `GET /changes?since=<cursor>` returns the routines and tombstones changed after a cursor (each write locks the user's row and numbers its change, so a page never skips one); `PUT /routines/{id}` with `If-Match: <revision>` creates or updates and answers `409` with the current row on a stale revision; `DELETE /routines/{id}` with `If-Match` leaves a tombstone; `PUT /runs/{id}` records a run summary from the routine's owner device only. The schema is `extensions/dynwork-routines/schema/01_dynwork_routines.sql`, installed at boot.
- **My routines page.** `/admin/routines` lists the signed-in person's routines (schedule, owner computer, on/off, last run) and recent runs, with pause, resume and delete. Creating and editing stay in DynWork.
- **Relay change hint.** `dynwork-relay` gains `Hub::notify_user_desktops`, which sends a `{"t":"<kind>.changed"}` control frame to a user's other desktops. Extensions publish it with `dynwork_relay::hint::publish` (a Postgres `NOTIFY` the relay listens to), because core gives one extension no handle on another; routines send `routines.changed`. Behind a transaction-mode pooler the notification is lost and desktops fall back to polling.

### Fixed

- `ammonia` 4.2.4 → 4.2.5 in `Cargo.lock` and `tests/Cargo.lock` (RUSTSEC-2026-0533).
- `deny.toml` ignores RUSTSEC-2026-0543 and RUSTSEC-2026-0555 (chrono and chrono-tz unmaintained, published 2026-11-17): not a vulnerability, and both come in through core, which has to move off chrono first.

## 0.82.0 — 2026-11-16

### Added

- **An HTML document opens as the page its author designed.** The Drive workspace shows an `.html` document in a sandboxed frame loaded from core's `GET /api/v1/documents/{id}/rendered` (`storage/files/js/workspace/doc/rendered.js`), with its own CSS, fonts and images, instead of reducing it to the rich-text schema. The frame carries no same origin, so the file cannot reach the session, cookies or API. An **Edit** switch (edit access only) opens the rich-text editor beside it and switching back reloads the page. Scripts and `https:` assets load only when the profile sets `files.documents.renderedHtml.scripts` and `files.documents.renderedHtml.remoteAssets`; both are off by default. Needs systemprompt-core 0.82.0.
- **Present works for an HTML document.** The toolbar's Present puts the rendered page full screen.

### Changed

- **systemprompt-core 0.82.0.** Every `systemprompt*` requirement in `Cargo.toml` and `tests/Cargo.toml` moves from 0.81.1 to 0.82.0 and resolves from crates.io; only the core crates move in the three lockfiles. The `[patch.crates-io]` blocks stay commented out and `bridge/CORE_REF` names `v0.82.0`. Core 0.82.0 adds database migration `009` (`schema_trigger_digests`), and the 0.82.0 schema rung is `tests/fixtures/schema/release-baseline-0.82.0.sql`.
- **An artifact resource is read as the caller.** The `systemprompt` MCP server authenticates a `resources/read` of `ui://<server>/artifact/<id>` and passes the caller to core, which answers only the user the artifact was stored for; any other caller receives the same answer as for an unknown artifact (`extensions/mcp/systemprompt/src/server/mod.rs`).

### Fixed

- **Choosing a heading in the outline scrolls the document to it.** The doc editor (HTML, Markdown, Word, OpenDocument text) answers the rail's `ws:reveal` and scrolls to the block with that id, at any depth; before, only decks and the comments pane answered it.
- **The toolbar's Present opens the slide show.** It starts the same presentation as the filmstrip's Present, from the current slide; before, it only asked for full screen on the editor canvas. The command announces `ws:present` and the mounted editor decides what presenting means.

## 0.81.1 — 2026-11-16

### Added

- **Per-connector lenient OAuth discovery.** `services/web/config/connectors.yaml` (new, extension-owned; core's `connector:` block rejects unknown keys) sets `discovery: strict | lenient` per MCP server id. `lenient` additionally accepts, on the endpoint's own origin only, protected resource metadata whose `resource` is the bare origin and an `authorization_servers` entry that is the metadata document URL (`/.well-known/oauth-authorization-server` or `/.well-known/openid-configuration`). Issuer match, PKCE S256 and trusted endpoint origins are enforced as in `strict`. A missing file or an unlisted server means `strict`; a file that does not parse is logged at boot and leaves every connector strict. The file is read at boot. Needed for servers such as dynapps-365, which strict discovery rejects with "OAuth protected resource mismatch". See `docs/CONFIGURED-CONNECTORS.md`.

### Changed

- **Built on systemprompt-core 0.81.1.** Every core crate pin, `bridge/CORE_REF` (`v0.81.1`) and the three lockfiles move to the published 0.81.1 release, and the bridge crate follows to 0.81.1. Core 0.81.1 only changes services `${VAR}` interpolation: a disk hook's `command` and a skill's carried-through `frontmatter` are never rewritten, and a placeholder naming a variable the client expands (`CLAUDE_PLUGIN_ROOT`, `CLAUDE_PLUGIN_DATA`, `CLAUDE_SKILL_DIR`, `CLAUDE_PROJECT_DIR`) is left as written in every field instead of failing the load as unset. This repo's `services/` tree uses none of those (its only placeholder is `advertiseHost` in `services/config/files.yaml`), so it loads exactly as before. Core 0.81.1 adds no migrations; the schema ladder gains its 0.81.1 rung.

### Fixed

- **ammonia 4.2.5 (RUSTSEC-2026-0533).** `Cargo.lock` and `tests/Cargo.lock` move `ammonia` from 4.2.4 to 4.2.5, which fixes a mutation-XSS bypass in HTML sanitisation; the advisory failed the Supply chain gate on every branch. `bridge/Cargo.lock` does not resolve `ammonia`.

## 0.81.0 — 2026-11-12

### Added

- **Unbounded body reads are gated.** `scripts/lint-unbounded-bodies.sh` runs core's gate against unbounded request and response body reads over `extensions`, `src` and `bridge/src`, and is part of `just lint-gates`.
- **`just vendor-add` and `just vendor-check`.** The recipes `scripts/vendor-add.py` and `scripts/check-vendor.sh` already name: `vendor-add NAME VERSION` vendors one npm package into `storage/files/js/vendor/` and records it in `services/web/vendor.yaml` with its approval fields cleared, and `vendor-check` validates the allowlist.

### Changed

- **Built on systemprompt-core 0.81.0.** Every core crate pin, `bridge/CORE_REF` (`v0.81.0`) and the three lockfiles move to the published 0.81.0 release; `rmcp` moves to `=3.9.0` in both workspaces, which resolves RUSTSEC-2026-0462.
- **MCP servers boot core's least-privilege host.** The `documents`, `systemprompt` and `agent-farm` binaries boot `HostContext::from_process_env()` instead of an `AppContext`, so they read no profile secrets source and receive only the database URLs, the verification keys and what their manifest entry grants under `secrets:`. Hop tokens are verified against the public key set and the configured issuer, and each tool call forwards its verified hop token to core's document and issue tools (`systemprompt_mcp_shared::auth::verified_hop_token`). The agent-farm server builds the farm without an AI service, so a rubric case started through its tools gets no judge score.
- **Core 0.81 adoption.** The three MCP binaries bind loopback only and admit identity through core's proxy-signed hop token (`HopVerifier`, required when the server's `oauth.required` is set), so `ToolAuth` and `ServerAccess` no longer carry a JWT verifier. Session, client and policy ids from requests are built with `try_new`, so a malformed id is refused at the boundary (the session detail page answers 400). The SSO alias routes pass core's `SessionCookie` to `into_response`; the local rewrite of the session cookie to `SameSite=Lax` is gone because core issues it that way. `MarketplaceError` boxes its `CatalogError` and `ConfigLoadError` causes, which grew in core 0.81. `deploy/loadtest/kind/services/ai/config.yaml` drops the `ai.mcp` and `ai.history.log_tool_executions` keys core no longer reads.
- **sqlx no longer builds its SQLite driver.** The root workspace dropped sqlx's unused `sqlite` feature, so no artifact links the bundled C SQLite affected by RUSTSEC-2026-0459; `.cargo/audit.toml` ignores the advisory because cargo-audit still sees `libsqlite3-sys` as an optional entry in the lockfiles.

## 0.79.0 — 2026-11-06

### Added

- **Live document workspace.** Drive opens documents, sheets and decks in a multiplayer editor, ported from the reference client. The document store and documents MCP server default on, so a deployment needs persistent storage before upgrading.
- **Desktop sync sends deletes and renames to Drive.** A file absent for two cycles and 15 seconds moves to the Drive trash, and the same bytes under a new name move the document. Nothing is trashed when the folder is empty or missing, or when a bulk threshold is passed; `drive deletes apply` and `drive deletes restore` decide held deletes.
- **Insert image on decks, Markdown export, readable proposals.** Decks accept uploaded PNG, JPEG, GIF and WebP (WebP is saved as PNG). Export as Markdown reports what it left out. Proposals show a plain before and after.
- **A folder picker for Move to folder**, which can also return a document to the top level.

### Changed

- **Built against published systemprompt-core 0.79.0.** Every core pin in `Cargo.toml` and `tests/Cargo.toml` and `bridge/CORE_REF` moved, and the schema ladder gained the 0.79.0 rung.
- **Export as PDF uses core's rich renderer.** Limits are stated in core's `documentation/documents.md`: no CJK or right-to-left text, and decks and sheets are simplified.
- **The scheduler now runs core's eight `document_*` jobs.** They were never declared here. Trash purge and blob cleanup run for the first time on upgrade, so check what they would remove on an existing deployment.

### Fixed

- **The sheet grid draws cell fill, font colour and text styles** for xlsx, including theme colours.
- **Deck pictures and tables can be moved and resized**, and the document toolbar draws SVG icons instead of symbol glyphs.

## 0.78.0 — 2026-11-04

### Changed

- **Built against published systemprompt-core 0.78.0.** Every `systemprompt*` pin in `Cargo.toml` and `tests/Cargo.toml` names `0.78.0` and `bridge/CORE_REF` is `v0.78.0`; the `[patch.crates-io]` blocks stay commented out and also list the new `systemprompt-brain` and `systemprompt-notifications` crates. Core's brain stays off here: no profile sets `brain.enabled`, so no consumer starts, no recall is wired and its routes answer 404. Core's new tables and migrations install regardless.
- **The scheduler declares core's outbox rollup and brain jobs.** `services/scheduler/config.yaml` names `outbox_backlog_rollup`, which compacts `event_outbox_backlog` on every install, and the five `brain_*` jobs, which return at once while `brain.enabled` is false, so the boot logs no unlisted-job warning for them.

### Fixed

- **The overview hides the Documents touched tile while the document store is off.** The tile linked to `/admin/drive`, which answers 404 when `files.documents.enabled` is false; `load_overview` now skips the count and the tile in that case.

## 0.77.1 — 2026-11-02

### Added

- **DynWork relay (`extensions/dynwork-relay`).** A new extension, linked into the server binary from `src/lib.rs`, that lets DynWork Mobile drive a DynWork desktop with no inbound port. The desktop and the phone each hold one WebSocket to `/api/dynwork/relay/v1/{desktop,device}`, and the relay routes their end-to-end-encrypted envelopes by peer id: only within one user, only phone to desktop and back, in order per pair, with the sender's id stamped by the relay. It never holds a key that opens them.
  - **Credentials.** A desktop presents its DynWork JWT: audience `bridge` or `api`, user type `user` or `admin`, and no delegation, plugin scope or purpose, so core's anonymous site session is refused. A phone presents a `dwr1_` device credential, stored only as its SHA-256. `POST /pairings` mints an opaque, one-time, 5-minute `dwp1_` pairing token, also stored only as a hash, and `POST /pairings/claim` redeems it once from the request body, never the URI. `GET /devices` lists the devices. `DELETE /devices/{id}` revokes a phone: its tunnel is cut at once, or within 2 s when the revocation comes from any other path. A desktop answers `409 desktop_not_revocable`.
  - **Delivery.** Each desktop holds a bounded ring of encrypted envelopes for a peer that is offline. The relay tells a user's desktops when a phone attaches or goes away, with a 34-byte presence message (version `0xFF`).
  - **Limits.** Devices per user, open pairings, envelope size, a per-socket rate, a tunnel cap, a heartbeat, and a 50-minute close with a reconnect hint, under Envoy's 3600 s.
  - **Shutdown and audit.** Tunnels run on core's `BackgroundTasks` and close with `1012` on shutdown or `StreamDrain`. Audit events (`connect`, `disconnect`, `pair`, `revoke`) carry ids only.
  - **Mobile sign-in.** `/api/dynwork/mobile/v1` signs the DynWork phone app in through the system browser and this instance's own login: a consent page in the instance's branding, then `dynwork://auth/callback` with a ten-minute, single-use code bound to a PKCE S256 challenge and the app's `state`. The code becomes a revocable `dwm1_` device credential (a phone in the same devices list, accepted on the device socket) and a one-hour JWT whose only audience is `dynwork-mobile`; `/refresh`, `/session` and `/revoke` complete it.
  - **Storage.** The tables are `dynwork_relay_devices`, `dynwork_relay_pairings` and `dynwork_relay_mobile_grants`, all cascading from `users`.
  - **Limitation.** One replica only; `extensions/dynwork-relay/README.md` documents the API, the limits and this limitation.
  - **Tests.** `tests/unit/dynwork-relay` and `tests/integration/dynwork-relay`. The integration suite includes a run of the router inside core's middleware stack, which shows that an open tunnel holds no `server.max_in_flight` permit. `scripts/lint-layers.sh` places the crate at the entry tier.

## 0.77.0 — 2026-11-01

### Added

- **Notification bell.** The admin top bar carries a bell over core's notification feed (`/api/v1/notifications`): mentions, shares and stream items, newest first, with an unread count kept live from `notification.created`, `notification.read` and `notification.escalated` on core's per-user AG-UI stream (`/api/v1/stream/agui`) and re-read when the stream reconnects. An entry marks itself read and opens the item's `open_url`; items at `human` attention are labelled "Needs you". Read state is core's, so the bell, the bridge and `documents_inbox` agree. A binary without the notifications feature answers 404 and the bell hides.
- **Group notification audiences.** `systemprompt-web-admin-identity` registers a `NotificationAudienceResolver` (`dynapps-groups`) for `group:<id>` subjects over the effective membership in `user_groups`, active users only, so streams, rules and subscriptions can name groups. Without a database pool the resolver fails, and core withholds the subject instead of delivering to nobody.
- **Notification declarations.** `services/notifications/` adds an `announcements` stream (everyone, silent, admins publish) and an `engineering` stream (the `staff` group) beside `issues`, a rule that caps document events written by agents at `agent`, evening quiet hours (Europe/Madrid) on `engineering`, and a subscription that brings admins into `engineering` as an hourly digest.

### Changed

- **Built against published systemprompt-core 0.77.0.** Every `systemprompt*` pin in `Cargo.toml` and `tests/Cargo.toml` names `0.77.0` and `bridge/CORE_REF` is `v0.77.0`; the `[patch.crates-io]` blocks stay commented out, so the image, CI and the bridge build from the released crates.
- **The Drive sync policy answers an agent cap.** Core 0.77 makes `AgentAccessPolicy::cap` required; `dynapps-drive-sync-saves` (`extensions/web/admin/governance/src/document_agent_policy.rs`) answers `edit`, as core's default does, so the cap of a document agents reach is unchanged and only the `replace_content` grant on the `drive_sync` channel differs from core.
- **The `documents` MCP server advertises tools only.** Core 0.77's `DocumentsMcpTools` no longer serves resources, so `extensions/mcp/documents/src/server/mod.rs` drops `list_resources`/`read_resource` and the resources capability; the server lists core's nineteen document tools.
- **Connector OAuth failures box their admin error.** `FlowFailure::error` is a `Box<AdminError>`; the error grew with core 0.77 past the size a `Result` error variant should carry.

### Fixed

- **Gates boot the PR's own image.** A `boot` job builds the runtime image from `Dockerfile` with the PR's server binaries (`CI_SERVER_BINS`) and boots it over the newest recorded release schema with the real `services/` tree (`scripts/boot-image-over-rung.sh`), and `Gates passed` requires it. Before, only `release.yml`'s upgrade-boot started the server.
- **The `issues` notification stream declares its publishers.** Core requires a non-empty `publishers` on every stream; boot refused `services/notifications/streams.yaml` without it.
- **A hotfix release no longer rebuilds a tree its PR already proved.** `release.yml` checks the merged hotfix PR's Gates proof and skips the cold static/clippy/test-hotfix pass when it is green; `scripts/check-hotfix-green.sh` matches the merged PR by head and base, because GitHub empties a run's `pull_requests` once the PR merges. The cold fallback installs `gcc-mingw-w64-x86-64` for the bridge's Windows clippy and has 150 minutes.
- **The macOS bridge builds on `macos-15`.** `macos-14` runners are in brownout and retire on 2026-11-02.

## 0.76.0 — 2026-10-29

### Added

- **User-facing Drive.** `/drive` lists a signed-in person's documents with core's `sp-document-browser` and creates one from an install template, and `/drive/{id}` shows the editor or preview by format with presence, comments, proposals, history and, for a person with `share` access, the share dialog. The document page asks core's document service for the viewer's access before it renders, so a person without a grant gets a 404. **My drive** sits in the sidebar's Account group while `files.documents.enabled` is on. The router reads the service from the extension context's dependencies and mounts `/drive` only when both are present. `docs/drive.md` describes the pages.
- **Drive administration.** `/admin/drive` gains an **Agent edits** control per folder that sets `agent_edit_policy` (`direct` or `propose`) and a **New document** form that creates one from a template, `dynapps-word` first. `/admin/drive/{id}` reads the document as a page in a Dynapps-branded sheet, offers an **Edit** mode that commits block edits against the loaded revision and reloads the head when a save is refused, shows owners, authors, grants and editors by name through `/admin/drive/people`, and gains sharing, comments and proposals through core's components. `storage/documents/`, the local blob store, is ignored.
- **Document analytics.** The skill and conversation analysis pages show the documents their runs created or edited, read from core's `report_document_revisions` view (`extensions/web/admin/analytics/src/repositories/analysis/documents/`). A conversation owns a revision carrying its context id, and a skill owns the revisions of the conversations its harness sessions ran, the sessions read from `analysis_skill_version_events` and joined through `conversation_facts`. The overview gains a **Documents touched** tile.
- **Drive sync saves under core 0.75's agent policy.** Core 0.75 denies every document agent capability unless a registered policy allows it, and the bridge Drive sync is an agent on the `drive_sync` channel whose commit is a `replace_content`. `systemprompt-web-admin-governance` registers `dynapps-drive-sync-saves` (`document_agent_policy.rs`), which allows exactly that capability on that channel and denies the rest, so uploads from a synced folder keep landing.
- **`just docs-smoke`.** The document store end to end against the installation running: the runtime and API boot on a profile over a throwaway database, and the `systemprompt-mcp-documents` binary runs as its own process. The agent's steps are MCP tool calls to the binary: a memo created from `dynapps-word` in one `documents_create`, a stale node guard refused as `guard_mismatch`, a one-op edit, a find-and-replace plus the next paragraph in one `documents_edit`, a Markdown append, a three-revision history, a comment resolved, an agent edit under a `propose` folder turned into a proposal and accepted, a note created from the compiled-in `dynapps-note` provider, and `documents_trash` refused as `agent_forbidden`, since core lets no agent trash a document. The people's steps are REST calls: the owner trashing the memo and bringing it back, with the agent's read in between refused as `trashed`, a group share, with the refusals before it and for an outsider carrying `error_key: not_found`, `/drive/{id}` per viewer, and the bridge Drive feed through a merged and a conflicting upload. The run fails when `tools/list` exceeds 7168 bytes (core 0.76 adds `documents_inbox`, 6659 bytes in all), a one-op edit result 400 bytes or a three-revision history 800 bytes. The Gates workflow runs it as the `docs-smoke` job, which `Gates passed` requires; `test-contract` no longer runs it.

### Changed

- **Built against published systemprompt-core 0.76.0.** The `[patch.crates-io]` blocks in `Cargo.toml` and `tests/Cargo.toml` are commented out, every `systemprompt*` pin names `0.76.0`, and `bridge/CORE_REF` is `v0.76.0`, so the image, CI and the bridge build from the released crates rather than the sibling checkout.
- **The bridge discovers its identity path and hosts from the gateway.** Core 0.76 removes `register_identity_source!` and `suppress_host_app!`; a shared bridge binary reads them from the instance's `/.well-known/systemprompt-bridge` document. `services/ai/gateway.yaml` gains `gateway.bridge_instance`, naming `/bridge-auth/device-link`, the Dynapps identity envelope at `/api/public/bridge/whoami` and the `Dynapps` display name, and the hosts shown before the first sync follow `services/external_agents`, where `codex_cli` is off. `bridge/src/main.rs` and `bridge/src/registry.rs` drop the macro calls.
- **Folder rules bind documents inside nested folders.** The governance extension's authorization decision (`extensions/web/admin/governance/src/authz_eval/mod.rs`) loads the rules of every ancestor folder a document-access request names and passes them to core's resolver, as core's own rule-based hook does, so a deny on an outer folder reaches a document in a subfolder. A failure to load an ancestor's rules answers `authorization_unavailable`.
- **An enabled but unusable Entra ID configuration refuses to serve.** Core's SSO discovery now
  fails on a provider factory error, so `entra_oidc::factory` returns `Ok(None)` while
  `services/web/config/entra-oidc.yaml` is absent or `enabled: false`, and an error naming the
  cause (`EntraSetupError::Incomplete` or `ClientSecretMissing`, an unreadable file, or a
  provider that could not be built) when it is enabled. The web extension's router is then not
  mounted and the error is logged, where it used to serve with the provider silently off.
- **Built against systemprompt-core `next` at fdcb4d434.** Both `[patch.crates-io]` blocks are
  active again and `bridge/CORE_REF` names that commit, which carries the document store past
  0.74.0: the `documents` server lists `documents_untrash` where 0.74.0 listed
  `documents_restore_document`, a refused tool result carries its code in structured content,
  and a refused document request answers the HTTP envelope with that code as `error_key` and
  the typed detail under `detail`. `tests/unit/mcp/src/documents_tools.rs` asserts the list.
- **The `dynapps-note` provider lives in `systemprompt-web-shared`.** `extensions/web/shared/src/documents_templates.rs`
  registers it with core's inventory, and `systemprompt-mcp-documents` links that crate, so the
  template a person sees in Drive is the one the documents MCP server instantiates. The web
  extension re-exports nothing for it; `docs-smoke` creates a note from it through the binary.

### Fixed

- **The Docker image boots with Entra ID enabled.** `services/web/config/entra-oidc.yaml` ships `enabled: true`, and core refuses to start an enabled SSO provider without its client secret, which `admin setup` does not mint, so a first boot of the image crash-looped. `docker/entrypoint.sh` writes `ENTRA_OIDC_CLIENT_SECRET` into the secrets file on first boot, `docs/install/docker.md` lists it, and the release workflow's upgrade-boot gate passes a placeholder.

## 0.74.0 — 2026-10-27

### Breaking

- **Request and config fields have one name each.** The agent-farm launch and eval bodies
  (`POST /api/public/agent-farm/…/launch`, `…/evals`) accept only `farm` and `agent`; the
  `farm_id` and `agent_id` spellings are refused as unknown fields. The branding section of
  `services/web/config/theme.yaml` reads only `theme_color` (the committed file is renamed).
  The run detail's Artifacts tab reads core's `DiffSummary` (`entries[].kind`) directly, so the
  file list shows again and the empty Size column is gone. `scripts/lint-serde-aliases.sh` runs
  core's gate over this repo with an empty `scripts/serde-aliases-allowlist.txt`.
- **`deepseek-v4-pro` and `go-deepseek-v4-pro` are separate models.** `deepseek-v4-pro` is
  deployed on `deepseek/api` alone, so an unhealthy DeepSeek endpoint can no longer make a
  member's OpenCode Go deployment its first attempt and bill the member's own plan.
  `go-deepseek-v4-pro` is its own model again, on `opencode-go/chat` with Go's prices, and is
  listed to OpenAI-family clients as it was in 0.72.1; the alias route is gone.
- **Access control, governance and gateway policies are core's planes.** `/admin/sync` reads
  their state from core's `config_plane_state` and applies them through core's
  `ConfigApplyService`; this install's write paths, sync planes and staged governance chain for
  the three are removed, and migration `025_core_owned_planes` drops their `sync_state` rows and
  the `governance_chain` tables. Groups and gateway routes stay install planes.
- **Model access is declared on `model/*`.** Core 0.73 removes `gateway.catalog_route_id`: a
  request no declared route matches is decided on its model entity. `rules.yaml` grants
  `model/*` in place of `gateway_route/*`, `legacy_map.yaml` carries `route_models`, the console
  projects a glob as the pattern entity core stores, and the after-the-fact ACL detector judges
  an unrouted request on its model.

### Added

- **Dynapps document templates.** `services/documents/templates/` is the document template catalog core loads at boot: `dynapps-word` (docx), `dynapps-sheet` (xlsx), `dynapps-deck` (pptx) and `dynapps-html` (html), each with a `title` placeholder defaulting to "Untitled" and at priority 200. The Office files were generated from core's blank documents through its own codecs, so every one projects and instantiates with the codec that will edit it.
- **`dynapps-note` template provider.** `extensions/web/src/documents_templates.rs` registers `DynappsTemplateProvider` with core's template provider inventory, shipping a Markdown note with the Dynapps byline. The web extension now depends on `systemprompt-provider-contracts` directly, because the facade does not re-export the registration macro's crate.
- **`documents` MCP server.** `extensions/mcp/documents` builds `systemprompt-mcp-documents`, which serves core's sixteen document tools (`documents_list`, `documents_search`, `documents_create`, `documents_read`, `documents_edit`, `documents_comment`, `documents_history`, `documents_proposals`, `documents_share`, `documents_access`, `documents_copy`, `documents_update`, `documents_trash`, `documents_restore_document`, `documents_export`, `documents_guide`) and the `ui://documents/document-preview` resource on port 5012. Each call is authenticated with the caller's OAuth token, recorded in the MCP access log and run as that user through core's tool executor, so the document store authorizes every read and write against the caller's own grants. `services/mcp/documents.yaml` declares it enabled with user-scoped OAuth. The binary is copied into the Docker image, listed in `CI_SERVER_BINS` for release builds, and checked by `deploy/self-host/preflight.sh` and `verify-node.sh`.
- The web extension depends on core's `files` extension and lists the `documents`, `document_folders`, `document_revisions` and `document_grants` tables it will read.
- **Drive admin pages.** `/admin/drive` lists a folder's subfolders and documents with format, head revision, live editors and last update, and `/admin/drive/{document_id}` shows one document's sandboxed preview, a download of its head revision, its revision history and its grants. Both are administrator pages under Platform in the sidebar. The page scripts read core's `/api/v1/documents` routes with the admin session, so the document service authorizes each row and the admin plane queries none of the document tables.
- **Core gates run here through the pinned core checkout.** `scripts/lint-async-trait.sh`,
  `scripts/lint-owned-tasks.sh` and `scripts/lint-stringly-errors.sh` exec the same-named
  script in `../systemprompt-core` at `bridge/CORE_REF` over `extensions`, `src` and
  `bridge/src` (`scripts/core-gate.sh`); while the pinned core's script does not take roots the
  wrapper prints `skip:` and passes, so the rule becomes live on the core bump that adds them.
  `scripts/check-gate-parity.sh` fails when a gate in core's `scripts/check-gates.txt` has
  neither a wrapper nor a line in `scripts/core-gate-map.txt`, so a new core gate is a decision,
  not a silent gap.
- **`scripts/lint-authoritative-reads.sh`.** Identity handlers that revoke sessions, roles or
  accounts must be mounted over `write_pool`, and every other caller of a revocation or login-code
  repository function must hold the write pool, so a lagging replica can never answer a
  revocation check.
- **`scripts/check-claude-code-version.sh`.** Every tracked Dockerfile that installs Claude Code
  pins it through one `ARG CLAUDE_CODE_VERSION` default, agreed across files; `@latest` and an
  unpinned `install.sh | bash` fail the gate. All of the above run in `just lint-gates` and the
  CI static tier.

### Changed

- **Built against systemprompt-core 0.74.0.** Every core crate pin in `Cargo.toml` and
  `tests/Cargo.toml` requires 0.74.0, `bridge/CORE_REF` names `v0.74.0`, and both
  `[patch.crates-io]` blocks are inactive, so the release builds from the published crates.
- **The shared document store is off by default.** Enable it with `files.documents.enabled: true` in `services/config/files.yaml` and `enabled: true` in `services/mcp/documents.yaml`. While it is off, core mounts no document routes, `systemprompt-mcp-documents` exits at boot naming the switch, `/admin/drive` and `/admin/drive/{id}` answer 404, and the Drive sidebar entry is hidden.
- **`scripts/check-core-ref.sh` proves the core patch is live.** With `[patch.crates-io]` active
  no tracked `Cargo.lock` may carry `[[patch.unused]]` and the root pin must equal the sibling
  core's workspace version; with the patch commented no `systemprompt*` crate may resolve from a
  `path+` or `git+` source.
- **Claude Code is pinned in both images.** `Dockerfile` installs the native client with
  `bash -s "${CLAUDE_CODE_VERSION}"` and `deploy/clean-client/Dockerfile` installs
  `@anthropic-ai/claude-code@${CLAUDE_CODE_VERSION}`; both default to 2.1.296.
- **`deploy/loadtest/kind/cluster.sh` defaults the image tag to the workspace version** read from
  `Cargo.toml` (`LOADTEST_IMAGE_TAG` still overrides it).

### Fixed

- **A node that migrates on boot applies its config planes after the admin bootstrap.**
  `docker/entrypoint.sh` ran `admin config apply` straight after the migrations, but the apply
  builds the full application context, which resolves the system admin, so a database with no
  admin user yet refused to boot. The apply now runs once, after `admin bootstrap` (a gateway
  node still skips the bootstrap), and `tests/unit/web/src/entrypoint_role.rs` asserts the order.

## 0.72.1 — 2026-10-22

### Changed

- Built on systemprompt-core 0.72.1 (`bridge/CORE_REF` is `v0.72.1`). The bridge fetches its profile with the member's own bearer, retries once with a freshly minted token when the gateway rejects a stale one, and writes OpenCode MCP entries with `oauth: false` so OpenCode does not probe bridge-owned servers.
- `services/ai/providers.yaml`: `opencode-go-anthropic` sets `credential_from: opencode-go`, so a member's single OpenCode Go key serves the Anthropic-protocol models (go-minimax, qwen) as well as the Chat Completions ones; members are no longer asked for a second key.
- The admin Member subscriptions page tells admins where members add their key (Dynapps app → Settings → Personal subscriptions).
### Changed

- **Every outbound HTTP destination passes core's SSRF guard.** Connector OAuth discovery,
  registration, token and userinfo requests, the MCP verification probe, Entra ID discovery,
  JWKS and token requests, the Fly Machines client, the farm worker's API base, the 1Password
  Connect URL and the console's OTLP collector probe all go through
  `systemprompt::models::net::validate_outbound_url`. Refusals are typed (`AdminError::OutboundUrl`,
  `SsoProviderError::OutboundUrl`, `FarmError::OutboundUrl`, `OnePasswordError::ConnectUrl`,
  `ProbeError::Url`) and keep core's `OutboundUrlError` as their cause. Plain `http` is accepted
  only for loopback hosts and, for the OTLP probe and the farm worker, Fly's private `.internal`
  names (`admin-core::util::outbound::validate_mesh_url`). New gate `scripts/check-outbound-urls.sh`
  (in `lint-gates`) fails any file that sends a reqwest request without calling the guard.
- **The at-rest master key is read from the secrets store only.** `secret_crypto::load_master_key`
  reads `encryption_master_key` through `SecretsBootstrap` and decodes it with core's
  `decode_master_key`; the `ENCRYPTION_MASTER_KEY` environment fallback and the connector
  client-secret environment fallback are gone, and so are their `scripts/env-var-allowlist.txt`
  entries. `SecretCryptoError` carries its causes (`InvalidKeyMaterial(SecretsBootstrapError)`,
  `Database(sqlx::Error)`, the cipher errors) instead of rendered strings.
- **Service state is owned and injected, never a process-wide static.** The public site's
  `services/web/` sections load once into `SiteConfig`, owned by `WebExtension` and attached to
  the router as an axum `Extension`; the blog config is loaded the same way (no `cached()`). The
  credential-lifetime `SecurityPolicy` lives on `ManagedState` and reaches the device handlers
  through it. The response secret scanner is built by core's scanner-registry factory from the
  services root. The authorization caches (`AuthzCaches`) and the subject-attribute caches share
  one per-database generation on the authz registry; `caches(pool).invalidate_all()` replaces the
  process-wide counter. The Entra ID provider factory loads
  `services/web/config/entra-oidc.yaml` itself, so `install_config` is gone. The agent farm's
  in-flight remote runs and taken runner machines live on `RemoteRuns`, built once by the web
  extension and shared by every `FarmState` in the process. New gate `scripts/lint-globals.sh`
  (in `lint-gates`) fails a `OnceLock`/`LazyLock` that holds service state.
- **Errors keep their causes.** `map_err(|e| e.to_string())`, `Result<_, String>` and
  string-only variants built from another error's text are replaced by `thiserror` enums with
  `#[source]`/`#[from]` across the admin crates (`DeclaredPoliciesError`, `DeclaredRoutesError`,
  `RenderRoutesError`, `DeclaredChainError`, `GroupsDocError`, `RulesValidationError`,
  `EntityRefParseError`, `HookValidationError`, `LaunchRefusal`, `RunAsError`,
  `SecurityPolicyError`, `AuthzReadError`, `ProfilePathsError`, the site `ConfigError`).
  `AdminError` gains `UnprocessableInput`, `ConflictingState` and `OutboundUrl`;
  `MarketplaceError` gains `Identifier`. The services-relative content-source and blog-config
  paths no longer fall back to `./services` when the profile is unavailable; the error is
  reported. New gate `scripts/lint-stringly-errors.sh` (core's rules over this repo, in
  `lint-gates`).
- **`scripts/check-sqlx.sh` catches the turbofish spelling** (`sqlx::query_as::<_, T>(`); the two
  runtime queries it missed, in the project detail page and the catalog inventory index, are now
  compile-time macros with their offline cache entries.

## 0.72.0 — 2026-10-22

### Changed

- **Built on systemprompt-core 0.72.0.** Every core pin (`Cargo.toml`, `tests/Cargo.toml`,
  `tests/unit/bridge/Cargo.toml`) moves to 0.72.0. Core runs one turn-normalisation pass before
  every upstream encoder (consecutive same-side turns merge, an unanswered `tool_use` gets a
  synthetic error result), forwards an Anthropic passthrough history as sent only when every
  `tool_use` is answered, gives OpenAI Chat clients thinking as `reasoning_content` with streamed
  `tool_calls` indexed from 0, and counts cached tokens in `prompt_tokens`. The bridge resolves the
  Cowork session by the deployment organization first and offers a picker when it is ambiguous,
  and a manual update check bypasses the gateway's release cache
  (`GET /v1/bridge/latest?refresh=true`).
- **The bridge points OpenCode at its loopback proxy, never the gateway.** OpenCode 1.19
  overrides `x-session-id`, which the gateway rejects, and only the proxy rewrites it; a proxy
  that never started renders no `baseURL` rather than falling back to the gateway.

### Added

- **Cross-harness gateway matrix.** `tests/integration/harness` replays Claude Code, Claude
  Desktop, OpenCode, Codex and Cursor requests, including 20 sanitised captures from the real
  CLIs in `tests/fixtures/harness/captured`, through the inbound parsers and outbound adapters
  of every catalogue provider, and checks tool-call pairing, headers and both the buffered and
  streamed reply in each client format.
- **Real-client smoke recipes.** `just smoke-harness-local` signs a throwaway `dynapps-bridge`
  in with the run's PAT and drives Claude Code, OpenCode and Codex through its loopback proxy
  (`CREDENTIAL=jwt|pat` keeps the direct lanes); the run's PAT is revoked and its sessions end
  on exit. `just smoke-harness-live` runs the same smoke against a deployed gateway.

## 0.71.0 — 2026-10-21

### Breaking

- **Built on systemprompt-core 0.71.0.** Every core pin (`Cargo.toml`, `tests/Cargo.toml`,
  `tests/unit/bridge/Cargo.toml`) moves to 0.71.0. Authz and policy are imported from
  `systemprompt::governance` (moved out of `systemprompt-security`, which the server no longer
  depends on), and the webhook handler charges rate windows through
  `GovernanceEngine::charge_and_evaluate`. Core 0.71.0 removes `GET /api/v1/core/oauth/callback`
  and makes the identity-keyed global rate window fail closed (`503` with `Retry-After`); see the
  core changelog for the full list.
- **Monthly quota windows are calendar months.** A monthly window is core's `calendar: month`,
  which resets at 00:00 UTC on the first. The `quota_month_window` job is deleted; migration 023
  rewrites every stored 31-day or 32..62-day window to `calendar: month` and carries the current
  month's usage into the calendar bucket.

### Added

- **Members bring their own subscription keys.** `opencode-go` (Chat Completions) and
  `opencode-go-anthropic` (Anthropic Messages) are `credential: user` providers with namespaced
  `go-*` model ids. A Personal subscriptions card on `/admin/profile` and `/connectors` stores,
  tests and removes a member's key in-process through core's personal-key store, and names the
  reason and the fix for each refusal. Admins see who holds a key per provider on
  `/admin/member-subscriptions` (metadata only; the sealed key never leaves the repository).
- **Member-key spend is reported apart from platform spend.** Requests with
  `billing_source = 'user_key'` are excluded from platform totals on the KPI strip and the
  requests page and shown on a "Member subscriptions (est.)" tile; the Cost tab reads the hourly
  usage rollup and splits each provider into its platform share and a "(member key)" line.
- **Content ingestion is versioned by release.** Ingestion runs under its own advisory lock and
  records the ingesting release in `content_ingestion_stamp` (migration 022); an older release
  refuses, so a previous-image pod cannot ingest its older tree over newer content. Ingestion
  (`blog_content_ingestion`, cluster scope) and the render (`site_render`, node scope) are separate
  jobs, and `site_render` is the boot job, so every replica renders its own `web/dist`.
- **Load test:** `--body claude-code`, scenario `s11-claude-code`, a ~15-minute smoke suite
  (`just loadtest-kind-smoke`) and `compare.py --budgets` relative budgets.

### Changed

- **Gateway nodes skip the admin bootstrap and the site render;** the entrypoint reads
  `server.role` from the profile.
- **Scheduler load:** an idle conversation rollup returns at once, `audit_chain_seal` and
  `trace_facts_rollup` run every 30 s instead of 10 s, and `conversation_rollup` runs in one
  transaction with a local `statement_timeout` and `work_mem`.

### Fixed

- **Agent farm:** each eval run records its driving replica (migration 021), so a booting
  replica resumes only eval runs whose driver is gone; a cancel served by any replica stops the
  run, and case workspace files go through core's file storage.
- **Retention:** raw evidence expires in batches of 5,000 within a 15-minute budget (migration
  020), and weekly and monthly archives live in file storage under `exports/<tier>/<period>/`,
  so any replica serves an archive another wrote.
- **Secrets:** `secrets_refresh` is node-scoped, so every replica reloads external secrets.
- **Governance:** the response secret scanner and the gateway-routes plane read the composed
  services root when a pinned bundle owns `ai/`.
- **Catalog:** `deepseek-*` and `go-*` are advertised on the openai surface, to OpenCode only.
- **Platform:** a service account create whose email another create claimed first is refused.
- **Supply chain:** `rustls-webpki` 0.103.16 and `webpki-roots`/`webpki-root-certs` 1.0.10 in
  every lockfile (RUSTSEC-2026-0381, -0382, -0383).

## 0.70.2 — 2026-10-18

### Changed

- **`just deploy` checks that every pinned services bundle can be served.** After
  `core-guard` it runs `scripts/check-deploy-sources.py`: each `oci.reference` in the deploy
  profile must resolve on GHCR, and each `owner: bundle:` in `rules.yaml` must match a pinned
  source and the reverse, so a bundle that would fail to fetch at boot stops the deploy.
- **A fresh local instance composes the agent-farm kit.** `setup-local` adds the
  `dynapps-agent-farm` OCI source and a GHCR pull token (`GHCR_PULL_TOKEN`, else
  `gh auth token`) to the local profile before first boot; without a token the instance boots
  without the kit and says so.
- `zip` is on 9; the source gates now also cover production env readers, test seams, ledger
  re-derivations, and core's swallowed-error and tracing-message scanners. Core stays on 0.70.0.

### Fixed

- **Claude turns route on the model, never on client tool names.** Claude Code resends its
  client tools (`WebSearch`, `WebFetch`, `ToolSearch`, …) in every request, so a gateway route
  predicate on those names matched every Claude turn. The route set is model-keyed only: every
  `claude-*` id is served by Anthropic, an explicit `deepseek-*` id by DeepSeek, and
  `e2e-mock-*` by the loopback mock. `scripts/check-gateway-routes.sh` (in `lint-gates`)
  refuses a client tool name in a route predicate.

## 0.70.1 — 2026-10-18

### Fixed

- **`just deploy-release` no longer aborts when the agent farm's runner pool holds a machine.**
  `scripts/deploy-observation.sh` required exactly one machine in the Fly app, so the 0.70.0
  deploy stopped before `cloud deploy` because a stopped `farm_runner` pool machine sat beside
  the API. It now selects the API machine (no `farm_runner` metadata, has services) and
  accepts farm runners (`metadata.farm_runner: pool`, the worker entrypoint, no services); zero
  or two API machines, or any machine of neither shape, still fail the deploy.

## 0.70.0 — 2026-10-18

### Added

- **DeepSeek is a second live upstream** (user-approved 2026-10-17), so the console can show a
  cost comparison against Claude. `services/ai/providers.yaml` gains the `deepseek` provider on
  DeepSeek's Anthropic-compatible endpoint (`https://api.deepseek.com/anthropic/v1`, anthropic
  wire: streaming, tools and thinking blocks pass through) serving `deepseek-flash`
  (DeepSeek-V4.1-Flash) and `deepseek-v4-pro` at DeepSeek's peak list rates;
  `services/ai/gateway.yaml` routes only `deepseek-*` ids to it, and Claude stays the default
  provider and model. The key is the `deepseek` profile secret. A running instance needs the new
  `gateway_route/deepseek-route` entitlement applied from `/admin/sync` (insert-only is not
  enough: the entity default changes from closed to open, so apply "overwrite" scoped to it).

### Changed

- **Built against published systemprompt-core 0.70.0.** Every core pin in `Cargo.toml` and
  `tests/Cargo.toml` moves to `0.70.0` and the `[patch.crates-io]` blocks are commented out, so
  the release compiles against crates.io rather than the sibling checkout. Core 0.70.0 ships
  migration `ai/043`, which a 0.69 replica cannot run beside, so the production rollout must
  stop the old machine before the new one starts (Recreate), not roll.
- **The `awscli` Docker stage pulls `docker.io/amazon/aws-cli:2.36.18`** instead of
  `public.ecr.aws/aws-cli/aws-cli`: ECR Public's anonymous pull limit failed image builds
  during the 0.69 release. Same image and tag, different registry.
- **`next` builds against core `next` again** (`bridge/CORE_REF` = 37c000a36): both
  `[patch.crates-io]` blocks are active. Integration for core's breaking changes: the governance
  hook charges core's Postgres rate windows before evaluating the chain (`rate_limit` now
  refuses an uncharged call), the calendar-month quota rewrite carries buckets per `shard` and
  the quota usage page sums a window's shards, service accounts are created through
  `ensure_service_account`, and farm runs mint keys under `security.api_keys.max_lifetime_days`.

## 0.69.1 — 2026-10-16

Bridge hotfix on the published core 0.69.0: the server crates are unchanged and the bridge
builds from core tag `v0.69.0-bridge.1` (`v0.69.0` plus bridge-only changes).

### Changed

- **`bridge/CORE_REF` may name a bridge-only core hotfix tag.** `scripts/check-core-ref.sh`
  and `scripts/sync-core-version.sh` accept `v<pin>-bridge.N` in published-core mode, and
  where a core checkout is present they refuse one that changes anything outside
  `bin/bridge`, so a bridge fix ships without a core release.

### Fixed

- **Claude Desktop connects for a Windows administrator running unelevated.** Windows ACLs
  `HKCU\SOFTWARE\Policies` read-only for a UAC-filtered token, so Connect and Update as
  administrator failed with `administrator rights required to write SOFTWARE\Policies\Claude
  under HKCU` and never prompted. That denial now takes the elevated-writer-then-UAC path, and
  a refused install reports `elevation_required` so its toast offers Update as administrator
  rather than Sign in again.
- **Setup health failures carry an action.** A drifted `policy <key>` row offers the Claude
  Desktop repair; host warnings with no local repair (evidence pending, feedback outbox full)
  offer Sync now.
- **The nightly audit run is scored and its delivery is counted honestly.** `farm_scheduled_run` takes a `case` (the scheduler entry names `nightly_previous_month`) and launches the run as that eval case, so it gets an eval result and a judge score; migration `019_farm_eval_scheduler_trigger.sql` lets eval runs record the `scheduler` trigger. A tool result whose body carries an `error` key now counts as a failed call, and DynBrain delivery needs a write that names the created document's `id` (run 1 reported a `Parent not found` reply as delivered).
- **Every dynapps-odoo write is gated, under either name.** `orm_post_message` and `orm_send_mail` join the nightly farm's denied tools, the governance write-gate also matches `post` and `send`, and it covers the bridge's `mcp__plugin_dynapps-portal_dynapps-odoo__` names as well as the gateway's `mcp__dynapps-odoo__`.

## 0.69.0 — 2026-10-15

### Added

- **A nightly, scheduler-started farm run.** The new `farm_scheduled_run` web job (`extensions/web/jobs/src/farm_scheduled_run.rs`) queues one farm run on core's `agent_runs` on the scheduler's behalf; `services/scheduler/config.yaml` runs it at 02:00 UTC for `accounting_night_audit` on `dynapps-night-audit`, launched as `ed@systemprompt.io`. The run records `triggered_via = scheduler` (migration `017_farm_scheduler_trigger.sql` widens the check), so its report and the farm pages show the scheduler started it. Run it by hand with `systemprompt infra jobs run farm_scheduled_run`.
- **A farm-level `tool_policy`.** `agent-farms.yaml` farms take `tool_policy: {mcp_servers, deny}`: `mcp_servers` is an allowlist (an agent naming another server is refused at launch) and `deny` is appended to every run's `--disallowedTools`.
- **The run report says what the nightly flow is judged on.** A farm run's report (`/admin/farm/runs/<id>` Report tab, `GET /api/public/agent-farm/runs/<id>/report`, the `farm_run_report` MCP tool) now carries the trigger (scheduler or manual), start and end, turns, tokens and cost, the run's MCP calls per server split into reads and writes, the governance `warn` findings of its sessions, the artifacts it wrote, whether its summary reached DynBrain (`delivery_status`) and the eval score. The observer tallies the calls from the run's events (`services/runner/tool_tally.rs`); migration `018_farm_run_report_metrics.sql` replaces the retired `odoo_writes` column with `mcp_calls`, `mcp_reads`, `mcp_writes`, `governance_warnings` and `delivery_status`. `/admin/farm` gains a "Nightly audit" strip over the last 30 days of scheduler-started runs.
- **Each farm run runs on its own Fly Machine** (`runner.mode: fly_machine`); a pooled runner is started after it is updated, and runner VMs post governance hooks to the public API URL.
- **Farm clients, per-agent run-as and task-completion reports**, with per-client dashboards, run-report and governance tabs and a `farm_dashboard` artifact.
- **Farm runs enforce their declared MCP tools**, deny undeclared built-in tools and confine runner egress.
- Interrupted farm eval runs resume at boot, and worker egress notes ship as runner events.

### Changed

- **The agent farm is cut down to one flow.** `services/web/config/agent-farms.yaml` declares one client (`dynapps`) and one farm, `dynapps-night-audit`: `run_as: {mode: user}`, so a run spends its launcher's own dynapps-odoo and dynbrain grants; MCP limited to those two servers; every dynapps-odoo write tool (`orm_create`, `orm_write`, `orm_unlink`, `orm_execute_kw`, `odoo_request_upload`, `odoo_attachment_link`) denied for these unattended runs; `claude-opus-5-5`, 40 turns, USD 8.00, 2400 s. The `acme-logistics` client, the Odoo delivery agents and their fixtures are gone, and so is the clients' `odoo_partner_id` (dropped by migration 017).
- **Odoo write-gating moved to `dynapps-odoo`.** `services/governance/config.yaml` now gates `mcp__dynapps-odoo__*` tools whose name contains `write`, `create`, `unlink` or `execute` (`orm_write`, `orm_create`, `orm_unlink`, `orm_execute_kw`) on admin or the new `odoo_writer` role, which replaces `odoo_destructive`; read tools pass. Under the current warn mode a write by anyone else is recorded as `warn`, and the server's `tool_policy: prompt` still asks before each call. `mcp_server/dynapps-odoo` in `services/access-control/rules.yaml` admits `odoo_writer` holders.
- **Built against systemprompt-core 0.69.0.** Every core crate pin moves to `0.69.0` (`Cargo.toml`, `tests/Cargo.toml`, `tests/unit/bridge/Cargo.toml`), `[patch.crates-io]` is inactive in both workspaces and `bridge/CORE_REF` names `v0.69.0`, and every lockfile is refreshed. Core 0.69.0 fixes the replica-identity claim that crash-looped `sp-e43527c1cbb5`.
- Every governance and quota plane, default quotas included, is in `warn`.
- Entra OpenID Connect is the only sign-in; the session cookie is `SameSite=Lax` after the Entra callback.
- The bridge carries Dynapps branding and no longer offers the GitHub, Salesforce or Atlassian MCP servers.

### Fixed

- Farm sync removes the farms `agent-farms.yaml` no longer declares when it seeds, so a farm dropped from the file no longer lingers in the database.
- The farm eval mean is taken from each run's own verdict, with infrastructure failures counted apart; run clients and reports are backfilled.
- A run credential's cost window admits one worst-case request.
- The macOS release smoke logs in to `https://dynapps.systemprompt.io` again, the bridge's default gateway. A later commit had reverted it to `https://dynapps.es`.

### Removed

- **The custom Odoo MCP server and its credential plumbing.** `extensions/mcp/odoo` (`systemprompt-mcp-odoo`), `services/mcp/odoo.yaml`, the per-person Odoo account link on `/admin/connectors` (`/api/public/admin/user/odoo-link`), the `odoo_api_key` machine-credential kind, the console's Run Odoo demo (`/admin/farm/demos/odoo`, `/api/public/admin/agent-farm/demos/odoo`) and `demo/agent-farm/odoo-seed.sh` are gone. Odoo is reached only through the hosted `dynapps-odoo` server, as each caller's own portal OAuth grant, which made the in-house server and its sealed API keys redundant. Migration `016_retire_odoo_mcp.sql` drops `odoo_user_links`, deletes `odoo_api_key` credentials and `odoo_destructive` grants, and narrows both CHECKs; `connector_credential_audit` stays (`schema/54_connector_credential_audit.sql`). The Dockerfile, `release.yml` smoke step and `deploy/self-host/preflight.sh` no longer expect the binary.
- Astound artefacts left from the fork.
- The disabled Entra SAML (ADFS) sign-in path and the legacy `/api/public/salesforce/token` accessor.

## 0.68.0 — 2026-10-14

### Added

- **Odoo MCP server and per-person Odoo credentials.** `extensions/mcp/odoo` (`systemprompt-mcp-odoo`, shipped in the image beside the agent and farm servers) exposes 41 Odoo tools behind a role gate, a demo scope, a required reason on writes, attribution footers and a `governance_decisions` audit row per call. The platform stores an `OdooApiKey` machine credential and per-person `odoo_user_links`, resolved by `resolve_odoo_credential`, with every credential use written to `connector_credential_audit` (migrations 004 and 005). "Run Odoo demo" re-seeds the `demo-*` records under a time-boxed destructive role.
- **Every farm run with a case is evaluated on completion.** The judge model comes from `services/web/config/agent-farms.yaml`; runs record how they were triggered (`api`, `mcp`, `console`, `demo`); the eval history is served at `/evals/history` and `/evals/suites/{id}/runs`, `farm_eval_results` accepts `since`, and the farm dashboard shows trends (migration 006).
- **Entra OpenID Connect is enabled for the Dynapps tenant.** `services/web/config/entra-oidc.yaml` names the Dynapps tenant and client ids and allows `systemprompt.io` addresses for the first test sign-in. The group-to-role ids are still placeholders, so a new account gets no roles and an existing account keeps its own.

### Changed

- **Built against systemprompt-core 0.68.0.** Every core crate pin moves to `0.68.0` (`Cargo.toml`, `tests/Cargo.toml`, `tests/unit/bridge/Cargo.toml`), `[patch.crates-io]` is inactive in both workspaces, `bridge/CORE_REF` names `v0.68.0`, and every lockfile resolves `rustls` 0.23.46 (RUSTSEC-2026-0346..0349). `docs/profile.schema.json` is regenerated for core 0.68.0's `Profile`.
- The runtime image installs `git`, `procps` and Claude Code: farm sync clones its kit with `git`, core's git runner reaps children with `/bin/kill`, and every farm run spawns `claude`.
- The farm eval judge asks for a JSON verdict instead of forcing `tool_choice`, which Claude Sonnet 5.5 rejects.

### Fixed

- **Farm sync on upgraded databases.** Migration 008 adds `agent_farm_agents.host`, which the base schema declared for fresh installs only, so every upgraded database failed farm sync on the missing column.

### Removed

- **The Paddle billing schema inherited from the template.** Migration 007 drops the `marketplace` schema (`plans`, `subscriptions`, `paddle_customers`, `paddle_webhook_events`); nothing read or wrote it beyond a boot seed of two placeholder plans.

## 0.67.0 — 2026-10-13

### Added

- **SSO on core's provider seam: Entra SAML and Entra OpenID Connect.** The hand-rolled SAML login is replaced by two providers registered on core's `SsoProvider` contract. `entra-saml` is the existing Microsoft Entra SAML path, aliased at `/admin/auth/adfs/*` and `/saml/metadata` so nothing in the IdP registration changes and every reason code is preserved. `entra-oidc` is new (`services/web/config/entra-oidc.yaml`): authorization code with PKCE and a nonce against the Entra app registration, the id_token verified through core's JWKS client with tenant and nonce pinned, and group overage refused. Core's `SsoDriver` owns state binding, replay protection, policy gating, federated resolution (`link_by_email` binds a verified email to the active account that owns it), role resolution and session minting; this repo registers the providers, a role resolver that keeps manually granted roles and revokes on demotion, and an event sink that records every login and the directory memberships it carried. Both providers' finish step is a pure validator, and the OIDC client secret is read per exchange so a rotation takes effect without a restart. Setup for both options: `/documentation/entra-id-sso-setup`.
- **1Password as a managed external secrets source.** `extensions/secrets/onepassword` registers the `onepassword` kind for a profile's `secrets.source: external`, with an `op` CLI backend (service account) and a Connect REST backend behind one provider: `op://` mappings or one item per deployment, fail-closed, the token never in YAML or an argument list. The `secrets_refresh` scheduler job reloads on the profile's `refresh_secs`; the configuration page shows the source, generation and key names with an administrator **Reload** action that writes an activity row. The root image installs `op` 2.30.0 and the Helm chart gains `secrets.mode: onepassword`. Operator guide: `/documentation/secrets-management` and `deploy/self-host/SECRETS.md`.
- **A farm belongs to a project.** `services/web/config/agent-farms.yaml` accepts `project:` on a farm (the Odoo delivery farm names `odoo-delivery`); farm sync writes it to `agent_farms.project_id`, the farm page shows it beside the owner, and the run facts view already scoped `scope: project` reads by it, so a project manager now sees the farm's runs. `run_start` with `origin: farm` refuses a `project` that is not the farm's own, since a farm run is attributed to its farm's project rather than to a caller-chosen one.
- **`agent-farm` MCP server for developers and project managers.** A new internal server, `systemprompt-mcp-agent-farm` (crate `extensions/mcp/agent-farm`, port 5011, OAuth scope `user`), gives Claude Code and Cowork a run-centric tool set over core's `agent_runs`: `run_start`, `run_status`, `run_events`, `run_cancel`, `run_list`, `run_facts`, `run_stats`, `farm_evals_run`, `farm_eval_results`, `analytics_costs`, `analytics_requests`, `analytics_skills`, `analytics_tools` and `catalog_list`. Every run tool resolves the caller into a viewer and admits only their own runs, their projects' runs, or everything for an administrator; `scope: all` is refused without an administrator role. Evals are deterministic assertions only. It ships in the new `dynapps-engineering` workspace and plugin with the `agent_farm_runs` skill, declared in `rules.yaml` for the `developer`, `project_manager` and administrator roles. Documented at `/documentation/agent-farm`. The admin server's per-call authentication and error replies moved to `extensions/mcp/shared` (`auth`, `reply`) so both servers share them, and the farm state builder moved into the farm crate (`state::build_farm_state_from_app`) so the web extension and the new binary build it the same way.

### Changed

- **Built against systemprompt-core 0.67.0.** Every core crate pin moves to `0.67.0` (`Cargo.toml`, `tests/Cargo.toml`, `tests/unit/bridge/Cargo.toml`), `[patch.crates-io]` is inactive in both workspaces, and `bridge/CORE_REF` names `v0.67.0`. Core 0.67.0 carries the SSO provider seam, verified-email federated linking and the external secrets source the Entra and 1Password integrations build on.
- The self-host `preflight.sh` checks that the image carries `systemprompt-mcp-agent-farm` beside `systemprompt-mcp-agent`, so a missing MCP binary is caught before the node boots rather than by the MCP validator at startup. The shared agent-run facts repository no longer probes for a `workflow_runs` table at runtime; this instance runs no workflow engine, so a `workflow_step` origin never appears and the lookup is empty by construction (the `check-sqlx` allowlist entry for it is gone).

### Removed

- The README coverage badge, which pointed at a `coverage/baseline.json` this repository does not track.

## 0.66.0 — 2026-10-13

### Changed

- **Built on published core 0.66.0.** Every core pin in `Cargo.toml`, `tests/Cargo.toml` and `tests/unit/bridge/Cargo.toml` is `0.66.0` from crates.io and `bridge/CORE_REF` is `v0.66.0`; the `[patch.crates-io]` blocks that built `next` against the sibling core checkout are commented out. Core 0.66.0 adds the `systemprompt::agent_runs` headless coding-agent executor and the `server.role: runner` node role (farm runs execute through it), service accounts (`users.account_kind`, users migration 024) that can never obtain an interactive credential, machine grants on MCP connectors, an issuer-set caller purpose carried to the credential broker, and the A2A 1.0.1 JSON-RPC binding (`A2A-Version: 1.0` is required on every agent JSON-RPC request; agent migration 016 rewrites stored `PENDING`/`UNKNOWN` task states). It also adds usage-rollup, trace-facts and tool-result ingest migrations across the ai, analytics, mcp, logging and database extensions and moves reqwest to 0.13. The 0.66.0 schema rung (`tests/fixtures/schema/release-baseline-0.66.0.sql`) records the schema at this release.
- **Service-account tokens are minted by core, not by Dynapps.** The credential broker opens a service account's sealed GitHub App key, Salesforce client secret or Atlassian API token and passes it to core's `connector_grant::MachineGrant`, the same minter core uses for connectors declared with a machine grant. Dynapps's own App JWT signer, GitHub and Salesforce token exchanges, Basic encoding and in-process token cache are deleted. Policy is unchanged: only a service account holds a credential, only a `workflow:<id>:write` or `farm:<id>` caller is issued one, and every issue and refusal is logged under `connector_broker`. Requires core with `MachineGrant::ApiToken` and `MachineGrant::authorization`.

### Added

- **Agent farm admin domain.** Farm runs execute through core's `systemprompt::agent_runs` instead of a local executor; runs carry a farm attribution dimension, purposed run credentials, and the attempt number stamped on finish.
- **Service accounts and machine credentials for workflows and farm runs.** External write-backs act as a per-definition or per-farm service account (a user with core's `account_kind = service`, which never signs in), not a global key. `/admin/identity/service-accounts` creates and deletes them and attaches, rotates and removes one machine credential per provider: a GitHub App installation, Salesforce client credentials or an Atlassian API token, stored sealed in `mcp_connector_machine_credentials` (migration `002_connector_machine_credentials.sql`). The credential broker resolves a service account's bearer from that credential and refuses (403, logged under `connector_broker`) any caller whose purpose is not `workflow:<id>:write` or `farm:<id>`. A farm names its account with `run_as` in `agent-farms.yaml` (migration `001_farm_run_as_service_account.sql`). `services/mcp/github.yaml` declares GitHub's hosted MCP server; no plugin enables it. New service accounts join the `service-accounts` group, which `rules.yaml` grants GitHub, Atlassian and Salesforce.

### Fixed

- **Brand surface matches dynapps.be.** The hero is a crescent-cropped image in a full-width pane (replacing the showreel), shown above content on mobile, and the light mobile menu draws only on brand tokens with no literal fallback colour.

## 0.65.0 — 2026-10-09

### Changed

- **Built on published core 0.65.0.** Every core pin in `Cargo.toml`, `tests/Cargo.toml` and `tests/unit/bridge/Cargo.toml` is `0.65.0` from crates.io and `bridge/CORE_REF` is `v0.65.0`; the `[patch.crates-io]` blocks that built `next` against the sibling core checkout during the hot-path work are commented out. Core 0.65.0 commits the gateway admission writes in one transaction, batches quota buckets, request messages and safety findings, shares one cached `PolicyResolver` per router, bounds Postgres prepared statements per connection (new profile key `database.pool.statement_cache_capacity`, default 100) and exports `db_pool_size` / `db_pool_connections` gauges. Its catalog reconciles no longer overwrite an entity's access columns, so a restart cannot flip route access. Core 0.65.0 adds no schema migrations; the 0.65.0 schema rung (`tests/fixtures/schema/release-baseline-0.65.0.sql`) records astound's own migrations up to this release.
- **Audit sealing and route entitlement are off the request path.** The audit chain is sealed by a background job instead of on every insert, and route entitlement is decided in-process when `governance.authz.hook.mode: extension` is set, with a cache in front of it. The sealer's advisory lock key no longer equals its job name.

### Added

- **Load-test rig.** A kind cluster runs the Helm chart against mock inference, with patched-image overlays, per-run fresh backends, route-state capture, statements-per-request and seal-lag measurement. The Helm chart gains `pod.extraVolumes` and `pod.extraVolumeMounts` on every pod.

## 0.64.0 — 2026-10-08

### Added

- **Tool schema meta-validation (REQ-043).** `extensions/mcp/shared/src/tool_schema.rs` checks each MCP tool's `inputSchema` and `outputSchema` against the JSON Schema meta-schema (`jsonschema` 0.56, no remote resolution) and the shapes providers refuse: top-level `type: object`, a `required` key `properties` does not declare, a `$ref` outside the document. The bundled `systemprompt` MCP server refuses to start on a violation, naming server, tool, side and rule; the request detail page badges a client tool schema that fails; and the new `scripts/check-mcp-tool-schemas.sh` gate checks schemas declared under `services/mcp/` (none today) and proves the checker against `tests/fixtures/mcp-tool-schemas/`. Servers that list tools only at runtime are registered by core and are not checked at registration.
- **Manager view of conversation history (FR-13.9 / REQ-045 / REQ-051):** a person holding the `project_manager` role now sees, at `/admin/history`, the conversations of every live member of the projects they are a live member of, and can open and export them; admins keep the full view and everyone keeps their own. The managed-members list is read per request through the `user_projects` view (`list_managed_member_ids` in `extensions/web/shared/admin-core/src/repositories/scope/membership.rs`), so expired, not-yet-valid or revoked memberships never widen the view. Opening someone else's conversation logs a `history_access` event naming viewer, owner and conversation.
- **Measured gateway overhead (OBJ-002 / NFR-1.6):** a nightly `gateway_overhead_rollup` job (00:10 UTC, `extensions/web/jobs/src/gateway_overhead.rs`) writes the previous UTC day's p50/p95/p99 of gateway overhead (`latency_ms - upstream_latency_ms` on completed, non-synthetic `ai_requests`, via `percentile_cont`), the same percentiles of upstream latency and the request count, per wire dialect plus an `all` row, into the new `gateway_overhead_daily` table (migration 117, kept 400 days). The console landing page `/admin` shows last night's figures with 30-night sparklines and a 30-night table. The self-host profile template now sets `server.metrics_port: 9090`, exposed on the compose network only, so the live `gateway_overhead_seconds` / `gateway_upstream_duration_seconds` histograms are scrapeable. Documented in `enterprise-analytics.md`.
- **Helm chart and GKE runbook (NFR-6.1/UC-43, NFR-4.4/UC-47, NFR-4.2/UC-20, NFR-4.3/UC-46, NFR-2.2/UC-19, NFR-2.1/UC-44):** `deploy/helm/systemprompt-astound/` deploys the image to GKE as a gateway Deployment (`server.role: gateway`, HPA, PDB) and exactly one admin Deployment (`server.role: admin`, `Recreate`), after a pre-install/pre-upgrade `migrate` hook Job, so the schema moves once before any pod rolls. Every pod runs the Cloud SQL Auth Proxy as a native sidecar with IAM auth, reads `secrets.json` from Secret Manager through the CSI driver, keeps files in GCS through Workload Identity, and meets Pod Security `restricted` with a read-only root and `emptyDir` for each writable path. GKE Ingress with a `/readyz` BackendConfig and 600 s timeout (or Gateway API), a default-deny NetworkPolicy and optional Managed Prometheus scraping are included. Runbook: `docs/install/gke.md`. The chart lints and renders, and its profile validates against `docs/profile.schema.json`, but it has not yet been installed on a real GKE project.

### Changed

- **Claude fails over to Vertex, not Anthropic (FR-2.4 / UC-22).** A new provider `vertex-anthropic-eu` (`services/ai/providers.yaml`) serves the Claude 5.x models from Vertex AI's `europe-west1` regional endpoint under the same `vertex` service account, as hidden `vertex-eu-claude-*` aliases priced at Vertex's 10% regional premium. The `claude-*` route and every `by_scope` project chain in `services/ai/gateway.yaml` now run `vertex-anthropic -> vertex-anthropic-eu`; `anthropic` is in no chain and is reached only by the explicit `anthropic-claude-*` ids and the `claude-native-tools` route. Haiku 4.5 has no regional twin. Operator note: request Claude quota for `europe-west1` on the Vertex project before relying on the fallback, or it answers 429 as well.
- **Documentation brought up to core 0.63.1.** The enterprise roadmap moves failover chains and per-project routing, per-key budgets and limits, scope attribution, in-flight redaction (built, not enabled here), the usage-anomaly alert signal and multi-node operation (concurrent boot, role split, load shedding) from "Coming" to "Shipped", each marked built or enabled, and its known-limitations table drops the per-key-budget row. Cost management, user access, audit and observability, model routing, gateway API, governance modes and OpenCode pages document the per-project window, reservation and the `429` body, cost-centre and practice dimensions and their OTLP span attributes, per-key limits (CLI and API), `route_match` values, the new metrics, the `https://<host>/v1` OpenAI base URL, a Google Cloud collector example (untested) and a VS Code Copilot Custom Endpoint section (not validated). A root `SECURITY.md` states supported versions, disclosure route and the telemetry statement, linked from `docs/README.md`.
- **Built on published core 0.64.0.** Every core pin in `Cargo.toml`, `tests/Cargo.toml` and `tests/unit/bridge/Cargo.toml` is `0.64.0` from crates.io and `bridge/CORE_REF` is `v0.64.0`; the `[patch.crates-io]` blocks that built `next` against the sibling core checkout are commented out. Core 0.64.0 adds deployment selection strategies and a context-window pre-check on the gateway (FR-2.2, FR-2.5) and archives users instead of deleting them, with restore inside the retention window and legal hold (NFR-5.2): users migration 022 and the `POST /admin/users/{id}/restore` route, recorded in the API contract baseline. The 0.64.0 schema rung (`tests/fixtures/schema/release-baseline-0.64.0.sql`) carries core migration 022 and astound migrations 117–119.

### Fixed

- **The audit chain no longer looks like a per-row fan-out, and `next`'s unit tier is green again.** `audit_chain_append` (`extensions/web/schema/51_audit_integrity.sql`, migration 120) seeds the chain head with one `INSERT … ON CONFLICT DO NOTHING` and then locks it, instead of looping until a `SELECT` found it; under READ COMMITTED a concurrent seed is waited for and then visible, so behaviour is unchanged, and the row-trigger cost gate (`tests/unit/web/src/migration_cost.rs`) passes without an exemption. The jobs registry test now expects `audit_chain_verify`, and `docs/profile.schema.json` is regenerated for core 0.64.0's profile type.

## 0.63.1 — 2026-10-08

### Fixed

- **Core 0.63.1: Fly replica identity; production deploy unblocked.** Core 0.63.0 refused `server.instance_id` on cloud profiles and expected the replica identity from `HOSTNAME`, which Fly does not export, so its deploy preflight rejected the production profile either way. Core 0.63.1 falls back to `FLY_MACHINE_ID`, passes it to subprocesses, and its doctor accepts a cloud profile without the key. Every core pin is `0.63.1` (including the four registry pins in `tests/unit/bridge/Cargo.toml`), `bridge/CORE_REF` is `v0.63.1`, and the 0.63.1 schema rung is the 0.63.0 schema, since core 0.63.1 has no migrations. Operator note: remove `server.instance_id` from any cloud profile before deploying.

## 0.63.0 — 2026-10-08

### Added

- **Practices on projects, exported on every gateway span.** Projects gain an optional practice (migration 116, `projects.practice`) beside their cost centre, set on a project's Settings tab or when creating it; an empty value clears it. A `practice` subject dimension (`extensions/web/admin/identity/src/authz/practice.rs`, rung 260) gives each person the practices of the projects they are a live member of, their primary project's first, so core attributes every gateway request to that practice by default and exports `systemprompt.scope.practice`. A caller picks another with `x-systemprompt-scope-practice`, and a quota window may key on `subject: practice`. It changes no access decision.
- **Core `usage_anomaly_scan` is scheduled.** Core runs only the jobs `services/scheduler/config.yaml` names, so its per-user anomaly scan never ran here. It now runs hourly beside the instance-wide `usage_anomaly` job, emitting `systemprompt_usage_anomaly_total{kind}` and a `usage_anomaly` event for alerting.
- **Cost centres on projects, exported on every gateway span.** Projects gain an optional cost centre (migration 115, `projects.cost_centre`), set on a project's Settings tab or when creating it; an empty value clears it. A new `cost_centre` subject dimension (`extensions/web/admin/identity/src/authz/cost_centre.rs`, rung 250) gives each person the cost centres of the projects they are a live member of, their primary project's first, so core attributes every `/v1/messages` and `/v1/responses` request to that cost centre by default and its OTLP exporter emits `systemprompt.scope.cost_centre`. A caller on several cost centres picks another with `x-systemprompt-scope-cost_centre`, and a quota window may key on `subject: cost_centre`. It changes no access decision.
- **Core pin moved to core `next` at `046600419`.** The bridge's OpenCode hooks plugin loads again (its template had carried a syntax error since 2026-09-17, so no OpenCode session reported skill use or linked its chat requests), the OpenCode desktop app counts as an installed OpenCode with an Open button, and the managed `opencode.json` sets `enabled_providers: ["systemprompt"]` so only gateway models are offered. Only `bridge/CORE_REF` moves; the core workspace version is still 0.62.0, so the pins and lockfiles are unchanged.
- **External agents:** `services/external_agents/opencode.yaml` registers OpenCode in the super-agent catalog (enabled), so administrators can toggle the host like Codex CLI and Hermes instead of it being implicitly on. The entry covers both installs — the CLI and the Electron desktop app read the same admin-managed `opencode.json`.
- **Docs:** `connect-opencode.md` gains a desktop-app section: the app needs no `opencode` binary on `PATH`, reads the same enrolment, exposes skills only through the model's `skill` tool (there is no skills list in its UI), and the bridge recognises the app bundle and offers Open. It also documents the `enabled_providers` allowlist the bridge now writes, which keeps OpenCode's built-in free models out of the picker.

### Changed

- **Built on published core 0.63.0.** Every core pin in `Cargo.toml` and `tests/Cargo.toml` is `0.63.0` from crates.io and `bridge/CORE_REF` is `v0.63.0`; the `[patch.crates-io]` blocks that built `next` against the sibling core checkout are commented out, so the release builds only against the registry.
- **`tests/unit/bridge` takes `systemprompt-wire`, `-gateway`, `-manifest` and `-models` from the registry** (`0.63.0`) instead of the sibling core checkout by path. With the patch blocks off, the path copies split from the registry `systemprompt-api` the desktop-policy test also uses, and the crate stopped compiling (two `RequestOrigin`s, two `InboundAdapter`s). Only `systemprompt-bridge`, which is not published, stays a path dependency.
- **Self-host: concurrent boot, read-only root and the GKE role split.** README drops "boot the nodes one at a time": core claims a per-node instance id, so nodes start together once `migrate` has run (upgrades stay rolling). The image keeps a stamped copy of its `storage/files` tree in `/app/share/storage-files`, and the entrypoint refreshes a `/app/storage/files` volume from it when the image changes, keeping uploads; the profile sets `services.cache_dir: /app/services-cache`, and the image pre-creates `/app/.systemprompt/sessions`, which `admin bootstrap` and `infra jobs run` write. README documents every writable path, `storage.backend: gcs` as the GKE choice, and exactly one `server.role: admin` Deployment (scheduler) with gateway pods on `server.role: gateway`. `verify-node.sh --role all|gateway|admin` skips the console, site, downloads and MCP checks on gateway nodes and expects no `/v1/messages` on admin nodes.
- **Attribution source `api_key` is labelled on the people and project pages** ("Bound to the API key"), and `services/gateway/policies.yaml` notes why it carries no `redact_categories`: core refuses un-redactable content even in warn mode, so redaction is switched on only with the enforce flip.
- **Self-host: migrate once, then boot; node role, load shedding and storage options.** `deploy/self-host/profile.yaml.template` sets `database.migrate_on_boot: false`, `server.role: all`, `server.max_in_flight: 512` and an explicit `storage: {backend: local}` with the `gcs` alternative documented beside it. Nodes no longer migrate as they start: `docker compose … run --rm app migrate` is the one-shot step (the image entrypoint runs `systemprompt infra db migrate` and `admin bootstrap`, then exits), run from one node before any node serves a new release, and the entrypoint skips its own migration whenever the profile sets `migrate_on_boot: false`. A profile without the key migrates at boot as before. README §5–§6 and SINGLE-NODE.md carry the new order, and README gains a read-only-root section mapping core's writable paths onto this image's; it recommends keeping the root writable for now because the image ships assets under `/app/storage/files`. The Dockerfile creates `/app/storage/data/scratch`, `/app/storage/exports` and `/app/services-cache` owned by uid 1000. The template needs an image built from core with these keys (the next release).
- **Gateway: per-project chains, a per-project quota window and scanner fault handling.** The Vertex `claude-*` route in `services/ai/gateway.yaml` gains `by_scope: {dimension: project, unmapped: shared}` with a chain for each declared project (`commerce`, `core`, `storefront`, `business-implementation`). Every chain is today the route's own Vertex-then-Anthropic chain, so routing is unchanged; each audit row's route match now names `scope:project=<id>`, and moving one project onto its own Vertex project or region is a provider entry plus one line. `services/gateway/policies.yaml` adds a daily per-project window (`subject: project`, $100, warn) after the user and organization windows: under `quota_fault_mode: closed` a person on no project ends evaluation there and is recorded as a quota warning, so give everyone a project before switching quotas to enforce. `safety.scanner_settings.secrets` sets `fail_mode: open` and `timeout_ms: 2000`, so a fault in the reply-only secrets scanner records a `scanner_failure` finding instead of refusing a reply that warn mode would have let through. `enterprise-model-routing.md` documents `fallbacks` and `by_scope`.
- **Core pin moved to core `next` at `eab3b5c4c`, and Astound adopts its breaking changes.** Gateway routes follow core's failover model: `services/ai/gateway.yaml` lists `fallbacks: [{provider, upstream_model}]` (core now refuses `fallback_provider` at load), the console route editor and the sync drift view carry `fallbacks` and `by_scope` instead of the two removed fields, and migration 114 moves `gateway_routes.fallback_provider` / `fallback_upstream_model` into a JSONB `fallbacks` chain (plus a `by_scope` column) so a console save never regenerates a file core refuses. Saving a gateway policy from the console now keeps the stored `safety.scanner_settings` and `redact_categories`, which the form does not edit. Managed Git source sync stages its checkout under core's storage scratch directory (`{paths.storage}/data/scratch`) and answers 503 if the profile's paths cannot be resolved, and `kit-export verify` passes core its scratch root. The `secrets` and `pii_extended` scanners register through core's settings-aware factory.
- **Cost attribution follows the gateway's scope decision.** `ai_request_scopes` now takes a gateway request's project and group from core's `ai_request_attributions` rows (the `x-systemprompt-scope-<dimension>` header, the API key's bound value, or the provider default) instead of always re-deriving them from `user_scope_defaults`, which remains the fallback for requests and dimensions core did not attribute. A new statement trigger on `ai_request_attributions` (`schema/40_request_scopes.sql`) writes the values inside the inserting transaction, so each request is still pinned when it happens. Migration 113 widens `ai_request_scopes.source` to `primary | header | api_key`: a key-bound value is its own decision and is not reported as the person's primary. Core's `default` source maps to `primary`.
- **Kits: authored skill frontmatter reaches the client.** Core now keeps every `SKILL.md`
  frontmatter key it does not own (`name`, `description`, `title`, `tags`, `category`,
  `display_category`, `hosts`) and writes it into the client `SKILL.md`, so a kit's
  `allowed-tools`, `disable-model-invocation`, `user-invocable` and `argument-hint` take effect
  in Claude Code instead of being dropped. `just kit-export`
  (`extensions/cli/kit-export/src/skill_md.rs`) now carries those keys into the exported
  `SKILL.md` too, after the platform's: first the ones in the instance's `SKILL.md`, in
  authored order, then any the imported `config.yaml` `frontmatter` records that the file does
  not; a source `SKILL.md` whose frontmatter is not a YAML mapping now fails the export rather
  than losing its keys. `systemprompt_kit_export::render_skill_md` is public so the projection
  is testable. Skills that carry such keys re-stamp once when the new core is adopted.
- **Kits: dev-only files stay out of the client tree.** Core now drops a skill's root
  `README.md`, its `tests/`, `test/`, `fixtures/` and `__tests__/` directories and its
  `*.test.*` / `*.spec.*` files on import, managed capture and client install, and honours a
  kit-root `.systempromptignore` (gitignore syntax) for the kit's own dev paths — before, all
  70 test and fixture files of a plugin and 11 of 20 skill READMEs reached every client.
  `deploy/kit/tools/sanitize-kit.py` applies the same filter, so a skill citing a file the
  bundle will not carry is a release-blocking error; `just kit-export` writes a starter
  `.systempromptignore` (`*.snap`, `coverage/`, `node_modules/`, `__pycache__/`, `.DS_Store`)
  into every exported kit; `deploy/kit/README-INTEGRATION.md` documents both. Each kit's
  bundle digest, and so its stamped plugin versions, moves once on the first import.
- **Core pin moved to core `next` at `239a64381`.** Core now merges user accounts through
  injected `OwnerReassignment`s. Each owning crate moves its own rows, and the users crate no
  longer writes other crates' tables on `admin users merge` or anonymous-user promotion.
  `UserRepository::merge_users` is removed, and `insert_governance_decision` takes any
  `PgExecutor`. Astound calls neither in a way that breaks, so no call sites change; only the
  root and `tests/` lockfiles move. Core's DB-backed tests now fail rather than skip without a
  database.
- **Core pin moved to core `next` at `4d166edb7`.** Core's MCP executor now claims tool-call
  intents through the `ToolCallIntentClaims` trait instead of reading `ai_requests` itself.
  The bundled `systemprompt` MCP server (`extensions/mcp/systemprompt/src/server/mod.rs`) and
  the two MCP integration suites now pass it an `AiRequestRepository`. Core also ranks popular
  content over the analytics report views, so the `site_content_prerender` job
  (`extensions/web/jobs/src/prerender.rs`) hands `prerender_content` a
  `ContentAnalyticsRepository`. A local database whose `web` migrations stopped at 55 cannot
  upgrade past 56 (`skill_version_impact` reads the `managed_invocation_attributions` table that
  core dropped). It predates the 0.56.0 schema-upgrade floor, so recreate it and run
  `systemprompt admin bootstrap`.
- **Admin crate split, stage 6.** The residual `systemprompt-web-admin` crate is gone. Its
  composition root — the admin API, SSR, bridge sign-in, webhook, secrets and share routers, the
  session and personal-access-token middleware, the sidebar marketplace context, the login page
  and the legacy-path redirects — lives in the web aggregator at `extensions/web/src/router/admin/`,
  mounted at the same paths. `systemprompt_web_admin::{admin_router, admin_ssr_router,
  bridge_auth_ssr_router, hooks_webhook_router, secrets_router, share_manifest_router}` import
  from `systemprompt_web_extension::admin`, which also re-exports the six admin crates as
  `admin::{core, analytics, catalog, governance, identity, platform}`. The temporary app-tier
  rule in `scripts/lint-layers.sh` and the residual crate's coverage row are removed.
- **Admin crate split, stage 5.** The analytics domain — the dashboards, requests, sessions,
  traces, conversations, history, tools, artifacts, skills, reports, overview, observability, the
  hook-tracking ingestion and every table and document export — is `systemprompt-web-admin-analytics`
  (`extensions/web/admin/analytics`), mounted at the same paths; `web/jobs` reads its rollups from
  there. Only the composition root (routers, middleware, login) remains in `extensions/web/admin`.
- **Admin crate split, stage 4.** The identity domain — users, groups, projects, roles, access
  control and entity access, the AD FS sign-in, dev login, sign-out, the people and account pages
  and the authz subject-attribute providers — is `systemprompt-web-admin-identity`
  (`extensions/web/admin/identity`), mounted at the same paths. `AdfsConfig`, the dev-login CLI
  entry points and `permissions_for_roles` import from there; the `services/` catalog readers the
  access matrix shares with the catalog pages, and the Salesforce identity read, moved into
  `systemprompt-web-admin-core`.
- **Admin crate split, stage 3.** The platform domain — sync, devices, the bridge identity and
  device link, connectors and connector OAuth, Salesforce identity and orgs, jobs and the
  configuration page — is `systemprompt-web-admin-platform` (`extensions/web/admin/platform`),
  mounted at the same paths. `SalesforceConfig` and the connector OAuth flows import from there;
  group-membership reads shared with identity and the bridge client constants moved into
  `systemprompt-web-admin-core`.
- **Admin crate split, stage 2.** The governance domain — governance decisions and chain, gateway
  routes and policies, approvals, secrets, plugin environment variables, the governance and authz
  webhooks and the request audit record — is `systemprompt-web-admin-governance`
  (`extensions/web/admin/governance`), mounted at the same paths; the `governance-ssr` cargo
  feature lives only there. Tool-activity reads shared with analytics moved into
  `systemprompt-web-admin-core::repositories::tool_activity`.
- **Admin crate split, stage 1.** The catalog domain — marketplaces, plugins, skills, agents, MCP
  servers, managed resources, the retention lifecycle page and the marketplace-version analysis —
  is its own domain crate, `systemprompt-web-admin-catalog` (`extensions/web/admin/catalog`), mounted
  by the residual admin crate at the same paths; `systemprompt_web_admin::repositories::{marketplace,
  mcp, lifecycle}` readers import `systemprompt_web_admin_catalog::…` instead. The shared pieces the
  split surfaced (tone tokens, retention view, byte formatting, the scheduled-jobs and share-token
  readers) moved into `systemprompt-web-admin-core`. The contract route parser and the template-link
  gate read the catalog crate's `routes/` too.
- **Page loads fail soft.** Every admin page collects the panels its loaders could not read into a
  `Faults` list (`systemprompt_web_admin_core::ssr::faults`) and renders the rest, listing the
  unavailable panels above the content instead of answering 500; `scripts/check-fail-soft.sh` fails
  a page handler that still discards a read error. `/admin/setup` now redirects (308) to the connect
  page, and `/admin/governance/attention` serves the attention counts the sidebar polls.
- **Admin times are shown in the viewer's timezone** (`systemprompt_web_admin_core::ssr::viewer_tz`,
  from the browser's IANA zone cookie, UTC when absent), and signing out revokes the session
  server-side (`/admin/sign-out`) rather than only clearing the cookie.
- **Admin console on phones.** Below 48rem every admin data table is drawn as a stack of cards
  instead of a squashed, sideways-scrolling grid: `storage/files/js/services/table-cards.js`
  copies each column's header text onto its cells as `data-label` (no template changes across
  the 139 table uses), and `06-table-cards.css` / `06-table-cards2.css` render the identity
  column as the card title, numbers and dates right-aligned against their labels, the actions
  cell as a card footer, an expandable row's detail as a full-width card beneath it, and a
  phone-only "Sort by" select in place of the hidden header row. A wide ledger opts out with
  `table_mode="scroll"` on `components/table` (marketplace versions, the sync diff, the trace
  turn list) and keeps a pinned first column. Without JS the tables stay as they were.
- **Mobile shell.** The topbar is sticky on phones (`03-shell-header-mobile.css`; `body` and the
  main column now use `overflow: clip`, since a hidden overflow made them scroll containers and
  defeated sticky), the ID search collapses behind an icon that opens a full-width row, the
  sidebar drawer is `100dvh` and `min(20rem, 85vw)`, locks page scroll, marks the page `inert`,
  traps Tab and returns focus on close (`sidebar.js`), and touch targets are 44px. The filter
  ribbon no longer carries `z-index: 1100`, which had painted it over the drawer and the topbar
  menu; it is raised only while one of its panels is open, and the topbar has its own
  `--sp-z-topbar` layer. Filter panels, dialogs, the export dialog, the side panel and row-action
  menus become bottom sheets on phones (`06-filter-ribbon-mobile.css`, `07-overlay-mobile.css`),
  KPI tiles sit two to a row with wrapping labels, chart cards size to their content instead of
  scrolling inside themselves (`08-chart-mobile.css`), form controls are at least 1rem so iOS
  does not zoom, and page header actions, breadcrumbs, tabs and pill rows scroll sideways with a
  fade instead of clipping (`04-page-chrome-mobile.css`). Breakpoints in the touched files are
  now rem (30 / 48 / 64 / 80); `10-responsive.css` and `07-field-details.css` were folded into
  the files that own their rules and removed.

- **Claude Code needs no beta workaround through the gateway.** The `400 context_management:
  Extra inputs are not permitted` that sp-dev's 0.62.0 image returns to Claude Code (its
  `vertex-anthropic` declares no `accepted_betas`, so the flag is dropped and the field sent
  alone) is fixed on `next` twice over: the `accepted_betas` declaration (`4b95e914`) and the
  pinned core (`65b0ba9a1`, contained in `4d166edb7`), under which a body field whose gating `anthropic-beta`
  flag a provider's `accepted_betas` drops is removed with the flag, and a field Vertex still
  refuses is learned and re-sent once. `vertex-anthropic` keeps `context-management-2025-06-27`
  in `accepted_betas` because Vertex serves context editing (beta), so Claude Code keeps it there.
  `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` is no longer needed in `~/.claude/settings.json`;
  `scripts/eval/run.ps1` stops setting it so eval runs send what a user's session sends, and
  `develop-claude-code` and `enterprise-model-routing` say so.
  `tests/unit/web/src/vertex_gated_fields.rs` pins the outbound body: the field reaches Vertex
  with its flag, and is gone when the policy drops the flag or the provider declares no list.

### Fixed

- **`install.sh` refuses macOS.** The Linux installer (`scripts/install-bridge.sh`, published as
  `/files/downloads/install.sh`) mapped an Apple Silicon Mac's `arm64` to the Linux `aarch64`
  tarball and installed a Linux binary into `~/.local/bin/astound-bridge`, which then failed with
  `exec format error`. It now checks `uname -s` first and, on Darwin, exits 1 naming
  `<download base>/astound-bridge-macos.dmg` before downloading anything; Linux is unchanged.
  `tests/release/macos-smoke.sh` pins both halves under a fake `uname`
  (`--install-sh-only` runs just that check, on any host).
- `07-panel.css` and `07-dialog.css` each had `transition` declarations whose property name had
  been lost, leaving orphaned continuation lines and, in the panel file, a selector list that
  swallowed the reduced-motion block; both are valid CSS again.

- **Admin crate split, stage 0.** The shared half of `systemprompt-web-admin` now lives in its own
  shared-tier crate, `systemprompt-web-admin-core` (`extensions/web/shared/admin-core`): the error
  type, view types, templates, SSR page shell and list view, the export framework, the access-rule
  ledger, the sync engine, scope and entitlement resolution, the principal and conversation
  readers, the authz provider registry, connections, and the entity panel. Anything that consumed
  those through `systemprompt_web_admin::…` (the web facade, `web/jobs`, `cli/dev-login`, the
  test workspace) imports `systemprompt_web_admin_core::…` instead. Three cross-domain lists
  became `inventory` registrations so the remaining domains can be carved into their own crates
  without depending on each other: export datasets (`export::registry::DataSetRegistration`,
  ordered), sync planes (`repositories::sync::registry::PlaneRegistration`) and the connection
  snapshot source (`connections::ConnectionSourceRegistration`). `scripts/lint-layers.sh`
  classifies the residual `extensions/web/admin` as app-tier until the split completes; the
  repository, HTTP-error, template-link and coverage gates scan both crates.
- Builds against core `next` at `bridge/CORE_REF` (`208ba1c3`), which adds
  `RuleType::extension_static` so an extension rule type is built from a literal slug in a `const`
  and a malformed slug fails the build; the five `authz/*` dimensions use it and the last
  `unreachable!` under `extensions/` is gone. The conversation fact row is now
  `ConversationFactRow { context_id, facts: ConversationFacts }` (serde-flattened, same JSON), in
  place of a macro-generated generic.
- **Lint bar.** `clippy::cognitive_complexity` is enforced (deny, threshold 30) and `just clippy`
  lints the `tests/` workspace with `--all-targets` under a strict mirror of the root lint set
  (`tests/Cargo.toml` lists the nine test-only relaxations). Comment gates now hold what the
  cleanup established: at most six `// Why:` blocks per production file, none inside a function
  body unless it is a `discard-ok`/`lint-ok` marker or names an external system, and a `// Why:`
  that opens as paraphrase fails `scripts/check-comments.sh`; `scripts/check-file-size.sh` warns
  on files within twenty lines of the ceiling. `scripts/audit-rust-standards.sh --dry-run` prints
  without writing `ISSUE.md`.
- Builds against core `next` at `bridge/CORE_REF` (`c8d340fe`, ahead of 0.62.0) with both `[patch.crates-io]` blocks active, so the gateway fix below ships with the config: a `anthropic-beta` flag the gateway drops now takes the body field it gates with it, and a body field an upstream refuses (`<field>: Extra inputs are not permitted`) is learned per provider, dropped and re-sent once, the way a refused beta already was. Core's `wire::anthropic::BETA_GATED_FIELDS` names the pairs; `UpstreamCall::{beta_policy, dropped_betas}` are the one policy header and body both apply.

### Fixed

- **Gateway:** Claude Code 2.1.283 failed on every prompt through the bridge with `400 context_management: Extra inputs are not permitted`. The client sends `anthropic-beta: context-management-2025-06-27` with a `context_management` body field; `vertex-anthropic` declared no `accepted_betas`, so the gateway dropped the header and forwarded the field alone, which Vertex refuses. `services/ai/providers.yaml` now declares the betas Claude Code 2.1.283 sends that Vertex serves (context management, interleaved thinking, effort), pinned by `tests/unit/web/src/vertex_accepted_betas.rs`. The `accepted_betas: []` from earlier today was a no-op: for Vertex an empty list and an absent one are the same policy, and the gateway's learned-beta retry only parses header refusals. Core `next` closes the category (a dropped flag takes its body field with it; a refused body field is learned and re-sent once); this entry ships on core 0.62.0 and needs only the config.

### Removed

- **AI catalog:** `openai.gpt-oss-120b` is dropped from the Vertex MaaS provider in `services/ai/providers.yaml`. It was advertised to every host while its upstream kept failing (`provider 'cerebras' secret 'cerebras' is not configured` in OpenCode logs on 2026-09-24), so a user who picked it got a dead model. The `vertex-gpt-oss` route stays for `gpt-oss-20b` until Google retires it on 2026-10-21.


## 0.62.0 — 2026-09-25

Built on core 0.62.0. Supersedes the unreleased 0.61.2 version bump; 0.61.2 was never tagged or published.

### Added

- **MCP:** signed identity accessor for externally hosted MCP servers. A server whose `external_auth.token_endpoint` names `/api/public/identity/<id>/token` receives, on every proxied call, a 5-minute RS256 JWT signed with the instance authority key (`iss`, `aud` = endpoint, `sub`, `email`, `name`, `iat`, `exp`, `jti`). The accessor is broker-only, requires a live session, refuses servers that are disabled or did not opt in, and enforces the `mcp_server/<id>` band in `rules.yaml`.
- **MCP:** `sfcore_dev` (the SFCore dev workflow server on Cloud Run) is registered and enabled, entitled to the `india-devs` group only.
- **Analysis:** conversations record active time (`conversation_facts.active_ms`, migration 110) with an active-time sort and totals; the list hides turnless contexts unless asked and defaults to the model breakdown; users' roles/scope and the skills table render as badge stacks.

### Changed

- **Core 0.62.0:** secrets bootstrap now mints `encryption_master_key` when it creates `secrets.json` and refuses to start when an existing secrets file lacks it, so the gateway accounting journal can no longer fail late at boot on a missing key. Astound's first-boot generation of the key (0.61.1) remains correct and is now also enforced by core.
- **Core 0.62.0:** the bridge lists 1M-context Claude models to Claude Desktop only as `<id>[1m]`, the form Claude Desktop resolves; the bare id is no longer offered alongside it.
- **Core 0.62.0:** bridge self-update downloads go to their own `updates/` directory instead of `staging/`, superseded downloads are pruned, and uninstall removes `updates/`.

### Fixed

- **Connectors:** `google_workspace` targets the real engine id `workspace-search_1789722022815` (the console appends a creation timestamp, so `workspace-search` answered "Cannot fetch Engine") and pins `list_engines` to the UK Sales collection instead of the `projects/-/...` parent Google rejects.
- **Release:** every lockfile now resolves core crates at one version. `bridge/` builds against core's `bin/bridge` by path, so regenerating `bridge/Cargo.lock` against a newer core checkout while the root stayed on 0.61.0 split `systemprompt-extension`, `-identifiers`, `-models`, `-provider-contracts` and `-traits` across 0.61.0 and 0.62.0, and `check-core-crate-versions.sh` failed the 0.61.2 Gates run.
- **Release:** upgrade-boot no longer passes on core's startup stub. Core's early-bind listener answers `GET /health` with `200 {"status":"starting"}` while bootstrap is still running, and the gate accepted any 200, so 0.61.0 and the first 0.61.1 attempt "passed" an image that then failed to initialise the `gateway` extension. The probe now requires `.status == "healthy"` or a 200 from `/readyz`, and prints the last `/health` body alongside the container log when it gives up. The `just claude` gateway probes and `just profile-check --live` use the same body check.

## 0.61.1 — 2026-09-25

Built on core 0.61.0 (no core release). Use this in place of 0.61.0: GHCR `:0.61.0` points at the `fd619fd6` build that failed upgrade-boot and lacks the first-boot `SYSTEMPROMPT_ADMIN_EMAIL` check, and that org package version cannot be deleted.

### Changed

- **Release:** `:latest` and `:X.Y.Z` are written only after the image passes smoke and upgrade-boot (new `promote-tags` job); `image-merge` pushes only `:sha-<7>`. A failed release no longer burns the create-once version tag or moves `:latest` to an unproven build.
- **Release:** astound's version is decoupled from core's. `scripts/sync-release-version.sh` sets only astound's own version; the new `scripts/sync-core-version.sh` owns the core pins and `bridge/CORE_REF`, and `release.yml`, `release.sh` and `check-release-merge.sh` check both, and the release notes name the core pin rather than the release version. An astound release no longer needs a core release; `just core-bump` adopts a core without touching astound's version.
- **Release:** the versioned base services bundle is published only after smoke and upgrade-boot pass.

### Fixed

- **Docker:** first boot without a profile now generates `encryption_master_key` into the new `secrets.json`. `admin setup` does not mint that key, and the gateway accounting journal refuses to start without it, so a fresh profile-less container failed at boot. The second 0.61.1 release run caught this in upgrade-boot on every attempt.
- **Release:** the smoke test (`release.yml`) and the production health watch (`scripts/deploy-observation.sh`) now expect the core version. Both `systemprompt --version` and `/health` report the core crate version, so after the version split both would have failed every astound-only release. The first 0.61.1 run stopped at smoke because of this, and published nothing but `:sha-0f96c9b`.

## 0.61.0 — 2026-09-24

### Breaking

- Every Vertex provider now reads the one `vertex` secret. `vertex-maas` and
  `vertex-maas-us-central1` in `services/ai/providers.yaml` switch `api_key_secret` from
  `vertex_maas` to `vertex`: a single service-account JSON in a single GCP project already served
  `vertex` and `vertex-anthropic`, and holding it twice under two names only let the open models
  fail with `Gateway API key secret 'vertex_maas' not configured` when the second copy was
  missing. An operator who set only `vertex_maas` must set `vertex` to the same document; the
  `vertex_maas` secret is no longer read. `docs/install/vertex.md`,
  `docs/install/required-secrets.md`, `deploy/self-host/SECRETS.md` and
  `scripts/profile-check.sh` describe the one secret.

### Added

- `scripts/check-retired-features.sh`, a `lint-gates` gate that fails when any tracked file names
  the knowledge bank outside the history allowlist (applied migrations, schema baselines, this
  changelog, dated ops analyses, demo transcripts).

### Changed

- Builds against published core 0.61.0; both `[patch.crates-io]` blocks are commented out and
  `bridge/CORE_REF` is `v0.61.0`. What an operator sees from core: a model whose provider has no
  usable credential or no pricing now answers 404 `not_found_error` instead of 502, and is left
  out of `/v1/models` and the bridge profile's `models`, so clients stop retrying it; an
  `anthropic-beta` value an upstream refuses (Claude Code's `advisor-tool-2026-03-01` after a
  Vertex failover to Anthropic) is dropped and the request re-sent once instead of failing; a
  forwarded `anthropic-beta` is narrowed to the provider's `accepted_betas`, so a Vertex provider
  forwards none unless it declares them; a Vertex provider on a non-Gemini wire configured with an
  API-key secret is withheld at boot; and the `report_*` analytics views are replaced in place
  rather than recreated on every boot. Core's AI Rust API changes (`UpstreamTarget::provider`
  returns `&ProviderId`, upstreams are built only from a catalog entry) do not reach this tree's
  code.

### Fixed

- The image refuses a first boot without `SYSTEMPROMPT_ADMIN_EMAIL`. With no profile mounted,
  `docker/entrypoint.sh` runs `admin setup`, which core refuses non-interactively without an
  administrator email; the container used to die inside setup. It now stops before setup with a
  message naming the variable. `.env.example` and `docs/install/docker.md` list it, and the
  release workflow's upgrade-boot gate passes one.

### Removed

- The direct OpenAI and Cerebras providers (`openai`, `openai-responses`, `cerebras`) and their
  gateway routes (`gpt-4.1*`, `o4-mini`, bare `gpt-oss-120b`). They existed to exercise the
  openai-chat and responses outbound wires, not to serve users; the open models are served from
  Vertex Model-as-a-Service, where `openai.gpt-oss-120b` stays. The `openai` and `cerebras`
  secrets are no longer read, and self-host `preflight.sh` no longer counts an `openai` key as a
  model provider.
- The Claude 4.x Opus and Sonnet models (`claude-opus-4-5` to `claude-opus-4-8`,
  `claude-sonnet-4-5`, `claude-sonnet-4-6`) from `vertex-anthropic`, and their
  `anthropic-claude-*` twins from `anthropic`. The 5.x family replaces them; `claude-haiku-4-5`
  and its dated alias stay. A request naming a removed id is refused (`allow_unlisted_models` is
  `false`). `tests/unit/web/src/ai_catalog_config.rs` pins the six served ids, bars the removed
  ones, and checks the removed providers stay gone and every Vertex provider shares `vertex`.

- The last traces of the knowledge-bank MCP server, whose code was removed in 348b8efb. Self-host
  `preflight.sh` no longer requires the `systemprompt-mcp-knowledge-bank` binary or reads
  `services/knowledge-bank/config.yaml`, and `verify-node.sh` no longer probes port 5030 or the
  retired `admin_console` agent. `render-profile.sh --bedrock-key` and the `bedrock_api_key` and
  `knowledge_database_url` secrets are gone; nothing reads them. The `app_knowledge` volume is
  gone from `docker-compose.yml` and `deploy/self-host/docker-compose.node.yml`. An existing volume
  is left unmounted and can be deleted with `docker volume rm`. The kit templates no longer
  include `knowledge-bank`. Also removed: `deploy/fly/knowledge-db/`, the three
  `docs/install/*knowledge*` guides, the `enterprise-knowledge-rag` documentation page (and its
  navigation and console links), `scripts/executive-insights/` (it called the removed tools and
  imported a deleted directory), and unused `wiremock`/`zip` test dependencies.
- pgvector is no longer required. `provision.sql` and `provision-bundled.sql` stop creating the
  `vector` extension, CI runs on plain `postgres:18`, and the deploy docs list only `uuid-ossp`
  and `pgcrypto`. The bundled and local compose files keep the `pgvector/pgvector:pg18` image so
  that databases created by earlier releases, which installed `vector`, still start and restore.

## 0.60.0 — 2026-09-23

### Breaking

- **Upgrade floor is 0.56.0.** Core's analytics migration 015 drops the feedback fact tables
  before the web extension's migrations run, and web 059, 071 and 084 still write or select
  them. A database left by 0.52–0.55.1 therefore cannot upgrade to this release in one step.
  Upgrade it to 0.59.1 first. The schema-upgrade ladder starts at 0.56.0
  (`FLOOR` in `scripts/check-schema-baseline.sh`); the 0.52.0–0.55.1 rungs are removed.

### Added

- **Claude on Vertex AI.** Every `claude-*` request now goes to the new `vertex-anthropic`
  provider: Claude on Vertex AI (publisher `anthropic`, `global`) under the `vertex` service
  account. It fails over to Anthropic's own API when Vertex is out of capacity or unreachable.
  Anthropic's API stays declared, with its models under `anthropic-claude-*` ids (catalog ids
  are unique across providers). Those ids are reachable directly, and each is the failover
  twin of its bare id, because core finds the requested model on the fallback provider by
  upstream name. The in-process AI service reaches Claude the same way
  (`ai.default_provider: vertex-anthropic`). The project's Vertex Claude quota is currently
  zero, so Claude traffic is served by Anthropic until the quota is raised.
- **Every model Vertex serves, priced from Google's published pages** (read 2026-09-23):
  - Claude Sonnet/Opus 4.5, Opus/Sonnet 4.6, Opus 4.7 and 4.8 beside the 5.x models, at
    Vertex's global rates. Each has an `anthropic-claude-*` twin.
  - The open models on the global MaaS endpoint: GLM 4.7/5/5.2, Kimi K2 Thinking,
    DeepSeek V3.2, MiniMax M2, Qwen3 235B, Next and Coder, and gpt-oss-20b/120b.
  - DeepSeek R1 on a new `vertex-maas-us-central1` provider.
  - Every Qwen, GLM 4.7/5, Kimi, DeepSeek and MiniMax MaaS endpoint, and gpt-oss-20b, retires
    on 2026-10-21. Core 0.60.0 hides a retired declaration instead of removing it, so those
    routes keep booting after that date.

### Changed

- **Core 0.60.0 (crates.io):** both `[patch.crates-io]` blocks are commented out and
  `bridge/CORE_REF` is `v0.60.0`. Core retires its feedback facts/snapshot engine, the
  reporting projection behind the `analytics` CLI, the managed admin routes nothing called
  (the managed `/api/v1` surface is now the four routes the bridge calls), and scheduler
  writes on idle ticks. It also gives the gateway and the in-process AI service one upstream
  seam, so both reach Vertex-hosted providers. See core's `CHANGELOG.md`.
- **Analysis → Versions** reads `conversation_skill_facts` (new, migration 104; kept forever
  like `conversation_facts`, filled by `conversation_rollup`) instead of core's normalized
  facts. A conversation is credited to the marketplace version served when it first invoked
  the skill — the old figures stamped the hash current at projection time. Users are now every
  person who ran those conversations (not only device-authenticated ones), requests are turns,
  cost is turn spend without side calls, and p50/p95 are over conversation-level latency. The
  365-day window is now real. Backfill after upgrading:
  `systemprompt infra jobs run conversation_rollup -p all=true`.
- **`conversation_rollup`** keeps a watermark (`conversation_rollup_state`) instead of
  re-reading a three-minute overlapping window every minute, so a conversation is rebuilt once
  per change. `-p lookback_minutes` is gone; `-p all=true` still rebuilds everything.
- **`plugin_usage_retention`** calls `expire_raw_evidence` (was `expire_feedback_raw`): plain
  90-day expiry of hook events, requests and their evidence, no longer gated on the feedback
  projection or core's snapshot compaction.
- The astound prerender job is renamed `content_prerender` → `site_content_prerender`; it
  collided with core's job of the same name.

### Fixed

- **macOS bridge updates:** every Mac bridge's update check failed with `gateway returned status
  404 Not Found from bridge-latest: no published build for platform macos`. The gateway's
  `bridge_releases.assets` map had no `macos` key, and the release published only the dmg,
  which the in-app updater cannot install. It installs a `ditto`-zipped, stapled `.app`.
  `scripts/package-bridge-macos.sh` now also stages `astound-bridge-macos.zip` from the same
  notarized bundle, and `tests/release/macos-updater-zip.sh` checks it the way the updater
  will. The release adds the zip to `SHA256SUMS` and cosign-signs it, the gateway image stays
  dmg-only, and `services/ai/gateway.yaml` maps `macos` to the zip. Mac clients update
  themselves once a release carrying the zip is deployed.
- **Tests:** the web wiring test no longer expects `managed_invocation_attributions` among the
  cross-extension tables (core no longer owns it, and 105 drops it). `059_feedback_ingestion`
  leaves the migration-cost baseline, since it no longer rewrites a hot table. The feedback
  upgrade test names the statement it expected to be rejected. The catalog tests pin the
  Vertex-served `claude-*` lineup, the `anthropic-claude-*` failover twins and both rate cards.
- **Schema registration:** the web extension registers its multi-table schema files with
  `SchemaDefinition::sql_only` instead of `new("", …)`, so `infra db doctor` no longer reports
  a declared table named `""` as absent.

### Removed

- **Feedback ingestion pipeline:** every `capture_feedback_*` row trigger (on `plugin_usage_events`,
  `ai_requests`, `ai_request_tool_calls`, `mcp_artifacts`, `conversation_analyses`,
  `managed_consumer_grants` and the four device-identity tables), the `enqueue_feedback_*` /
  `feedback_normalized_*` functions, the `feedback_ingestion_{outbox,backfill,evidence}` tables,
  the `feedback_ingestion` job and its seed (migration 105). Each hook event or request
  settlement re-enqueued its whole client session (113 ms a row on `ai_requests`) for a
  projection only the Versions pages read. `feedback_authenticated_events` and
  `analysis_skill_version_events` stay.
- **Audit-event NOTIFY triggers** on `governance_decisions`, `ai_requests` and
  `plugin_usage_events`, and the `audit_event_bus` listener nothing called (migration 106).
- **`ingestion_outbox`** and `drain_ingestion_outbox` (migration 107): `/hooks/track` now adds
  each accepted event's counts to `plugin_session_summaries` in the transaction that inserts it
  — one row written per event instead of a whole-session recompute per drain.
- **Dead schema** (migration 108): `daily_summaries`, `admin_traffic_reports`, `tenant_activity`,
  `session_ratings`, `skill_ratings`, `user_profile_reports`, `session_transcripts`,
  `session_cost_snapshots`, `ingestion_repairs` and the views `conversation_rollups`,
  `conversation_analysis_rows`, `v_all_activity` — none had a reader or a writer. The always-empty
  Rating column on the project page and report goes with `skill_ratings`.
- **Scheduler:** the `feedback_ingestion`, `feedback_snapshot_processing`,
  `feedback_facts_processing` and `service_registry_gc` entries in
  `services/scheduler/config.yaml` (three of them ticked every 5 s).
- `repositories/analysis/retained.rs` and its five queries (no production caller), and the
  uncompiled `jobs/src/bundle_admin_js.rs`.

## 0.59.1 — 2026-09-23

### Removed

- **Admin:** the `external_agents` repository module (97 lines), the unused `GroupStats` type,
  and ten unused conversion helpers in `numeric.rs`. All had zero callers. `external_agents`
  was invisible to `check-dead-repository-code.sh` because that gate skips files whose head
  carries `#![cfg(feature = ...)]`.

### Added

- **Gate:** `check-field-copy-from.py` rejects a `From` impl whose body only copies fields
  across, name for name — the shape of a type declared twice. `check-duplicate-types.sh`
  cannot see this: it compares names within a crate, and such pairs differ in both. On its
  first run it found three in `extensions/`, one genuine (collapsed) and two imposed by
  `query_as!` needing a flat column struct (annotated with the reason).

### Fixed

- **Schema:** the upgrade ladder could not replay past 0.52.0, so no established database could
  reach this release. Five migrations (`049`, `050`, `063`, `067`, `073`) only re-created
  declarative views over `ai_request_payloads.offered_tools`, a column core's ai `033` has since
  moved into `ai_tool_catalogs`; carrying no state of their own, they are now `.tombstone` files.
  Core 0.59.0's boot-time migration parser then refused `085` for naming a declarative-only view,
  and three rollup refreshes (`085`, `099`, `102`) called `refresh_conversation_facts` before the
  declarative pass had created `tool_activity` and `conversation_requests`; each is now guarded on
  `to_regclass`. `097` could not re-shape `conversation_metrics_for` in place (42P13) and left the
  superseded three-argument `conversation_request_kind` behind, so it drops its dependents and both
  functions first. Every edited migration names the checksum it supersedes, so an established
  database moves its tracking row without re-executing. `tests/integration/schema-upgrade` is the
  only tier that exercises this path.

- **Gateway (core 0.59.1):** core's `infra/events` migration `007` dropped
  `event_outbox_actor_id_check` assuming migration `001`'s `event_outbox_actor_id_nonempty` stood
  beside it. Restoring a release snapshot stamps that 001-era `ALTER` rather than executing it, so
  the auto-named check was the only one and `event_outbox.actor_id` was left unguarded on every
  upgrading instance. Core 0.59.1's migration `008` restores it; this release pins it.

- **Database:** boot printed twenty-six warnings before serving a request, and none of them was
  actionable. Four were live tables owned by no extension — `evaluation_queue`,
  `evaluation_reports`, `evaluation_runs` and `session_analyses`, all empty, left by the deleted
  evaluation engine along with four views over them; migration
  `103_drop_evaluation_engine` retires the lot, idempotently, because the drops in `074`/`085`
  are stamped applied yet the objects were still live (restoring a dump older than a drop puts
  them back and nothing notices). The other twenty-two were the boot `@cost` audit reading the
  whole migration catalogue: every one already grandfathered in
  `tests/unit/web/migration_cost_baseline.txt` or core's, and none fixable, since a migration
  that has run cannot be made cheaper by a comment. Core f0e25fdb3 narrows that warning to a
  migration still pending against a hot table that already holds rows, and reports the row
  count. The static whole-catalogue gate in `tests/unit/web/src/migration_cost.rs` is unchanged
  and neither baseline file is touched.

- **Admin:** `?preset=90d` meant 90 days on three pages and silently fell back to 30 on
  another, and `1d` resolved on three pages and nowhere else. `TimeRangePreset` is now the one
  table, carrying `90d` and the `1d` alias, and three hand-rolled copies of its `as_str` are
  gone — the compiler found them once the enum gained a variant.

- **Gateway (core 0.58.0):** bridge sign-in on an instance behind an untrusted reverse proxy
  failed with `auth: gateway returned status 429 Too Many Requests from session-pat`, which
  reads like a rejected token but is a rate limit. `/v1/auth/bridge/*` now has a budget of its
  own (`rate_limits.bridge_auth_per_second`, default 20) instead of sharing one with
  `/v1/messages`, so inference traffic can no longer starve sign-in; a refused request is now
  logged instead of discarded; and the limiter warns when it is bucketing every client onto one
  proxy address. Operator write-up and the fix for `sp-dev.astound.digital`:
  `docs/ops/sp-dev-gateway-429.md`.

### Changed

- **Admin:** a personal access token is now accepted on the transcript exports
  (`/admin/export/transcripts`, `…/preview`, `…/{context_id}`) as well as the table
  exports, so an analysis job can read conversation records without a browser
  session. The token still resolves to its owner and passes the same gates a
  session does: a transcript outside the owner's view is a 404, as in the
  console. A user's own transcripts are `/admin/export/transcripts?source=history`
  and their per-conversation figures (turns, tokens, cost) `/admin/export/history`;
  the console sources still need a console seat. Every other admin route still
  refuses a PAT (`extensions/web/admin/src/middleware/pat.rs`), and
  `tests/contract/admin/src/pat_export_contract.rs` pins all of it end to end.

- **Profiles:** `rate_limits.gateway_per_second` (100) and `rate_limits.bridge_auth_per_second`
  (20) are now declared explicitly in `deploy/self-host/profile.yaml.template` and both local
  and production profiles. No profile in this repo had ever set a rate limit, so every
  deployment was running invisible serde defaults — including the gateway budget that caused
  the sign-in outage above.

- **Bridge:** the Profile page no longer polls `/v1/bridge/profile` and `/profile/usage` every
  30 s while open (`bridge/web/js/components/profile-connections.js`); it refreshes when the
  window regains focus or visibility, which is when a connection made in a browser can have
  changed. Those two polls were 61k of the rows in a three-week production `logs` table.
- **Schema:** `conversation_requests` and `conversation_metrics_for` (`extensions/web/schema/
  27_conversation_requests.sql`, migration `097`) read "offered tools" from
  `ai_request_payloads.offered_tools_sha256`, the digest into core's new `ai_tool_catalogs`
  table; core ai migration `033` drops the old JSONB column with CASCADE, and `097` re-declares
  the view on the upgraded database.

## 0.58.0 — 2026-09-21

### Added

- `astound-salesforce` replaces the UK-only sales workspace with the 32
  workflows from Salesforce's public Sales Cloud plugin, adapted to remove
  collaboration-channel dependencies. Three org-specific Headless 360
  connectors provide governed reads, approval-gated writes and dynamic widget
  results that the tool ledger retains as UI artifacts.

### Changed

- Core dependencies now resolve from the published 0.58.0 crates rather than
  local path patches, including gateway prompt-caching and model-catalog fixes.

- Salesforce org declarations now select `sobject_all` or `headless_360` with
  a backward-compatible `server_kind`; existing CRM connectors retain their
  original tool surface. The Salesforce marketplace is granted by a verified
  Headless 360 connection instead of UK group membership.

### Removed

- The `astound-sales-uk` marketplace, its ten legacy skills and the static UK
  Client Report artifact are retired in favor of the connection-scoped
  Salesforce catalog and per-run widgets.

## 0.57.0 — 2026-09-19

### Breaking

- Connector IDs now identify Google Workspace and each Salesforce CRM tenant.
  Users must reconnect renamed connectors because existing OAuth grants bind
  the original provider identifier.

### Added

- Overview and analytics dashboards include dimension series, KPI tiles and
  charts for comparing activity across time and organizational dimensions.

### Changed

- Server, test and bridge dependencies adopt published core 0.57.0; the bridge
  source is pinned to `v0.57.0`. Both local core patch blocks are removed.
- Releases promote a frozen candidate through a pull request. The latest Gates
  run on the exact `next` push is the build and test proof; the promotion PR
  verifies that proof and the merge tree without repeating the matrix.

### Fixed

- Connector tools receive configured infrastructure arguments from the gateway.
- Release deployment waits for both the Fly digest and update timestamp to
  change and for a healthy target-version response before observing health for
  five minutes. Failed health probes stop acceptance and retain the worktree.
- Dashboard layout hash parameters no longer shadow row title and page fields.

## 0.56.0 — 2026-09-18

### Added

- Tools and artifacts are distinct. `artifact_kind` (schema
  `46_tool_artifacts.sql`, migration 087) is the one rule: a tool call is an
  *artifact* only when a person can view or retrieve what it produced — a
  file edited, written or read (`file`), an MCP Apps UI resource (`ui`), a
  typed card such as a table, chart or report (`card`), or a retained
  structured body with a preview (`body`); a Bash, Grep, search or untyped
  result is a plain tool call. The `tool_activity` view applies it to every
  ledger row and `conversation_facts` counts by it (`artifact_count`, plus
  new `artifact_files` / `artifact_cards`), so the Conversations and Skills
  rows, the conversation record and both new pages agree. The sidebar entry
  **Tools & artifacts** opens `/admin/tools` (every tool call: kind, server,
  input summary, state, duration, governance decision, person, links to the
  session, conversation and artifact; KPIs, charts, breakdowns, ribbon
  filters) and a re-scoped `/admin/artifacts` (only rows with a kind,
  filterable by kind, with a preview or path affordance); the old
  "structured only / show all results" toggles are gone. The conversation
  page splits its tool table into **Tools** and **Artifacts**.
- AI reports on demand. `/admin/analysis/reports` lists and requests
  reports over a scope (global, marketplace, skill, or the current page's
  filters via **Report on this view** / **Generate** in the banner under the
  Conversations and Skills headers). A request stores a pure-SQL digest of
  the record (`analysis_reports.inputs`: totals, top skills, models, people,
  worst and best judged conversations, cost outliers, denial clusters,
  intent and client mix — never a transcript) and starts the one call to the
  judge model on a background task; the report page shows a loading widget,
  polls `…/status` and refreshes itself when the headline, the
  `ok | watch | degraded` assessment, themes with evidence links into
  Conversations, Skills and Tools, and recommendations are in. There is no
  queue and no job. The latest global report's headline sits in the banner.
- Judging from the list. Every unjudged conversation row carries a **Judge**
  button (`POST …/{context_id}/judge` with `back=`), the header offers
  **Judge N unjudged** over the current filters and the bulk bar **Judge
  selected** (`POST /admin/analysis/conversations/judge`, up to 200 per
  click, console-only). A judged row shows the verdict — intent, outcome,
  summary and rationale — in a hover/focus card instead of a truncated
  title attribute.
- Export from a selection or a bucket. Conversations, Skills, Tools and
  Artifacts rows have checkboxes (`components/table-select`, shift-click
  ranges) that enable a sticky bulk bar with **Export selected**; every
  breakdown row and every active filter chip carries a download glyph for
  exactly the rows it selects. The datasets accept `ids=` and ignore the
  window when it is present. The export dialog is rebuilt: one window
  control at a time (the three fieldsets used to render together), two
  panes, a grouped multi-column column checklist with a filter box and
  All / Default / None, a dataset description, a selection or bucket strip,
  and the last format and columns remembered per dataset.
- Presentation. KPI tiles take an `icon` and a `spark` in a reserved trend
  column (`components/kpi`, `05-kpi.css`) so a sparkline can no longer sit
  over the value; a shared inline icon set (`components/icon`) heads tiles,
  columns, ribbon pills and help entries; the nine stacked selects became a
  filter ribbon (`components/filter-ribbon`, `analysis::ribbon`) whose pills
  list only the values the filtered set contains, with counts and chips;
  charts are padded to the whole window (`generate_series` buckets, zeros
  included) and draw a dot per bucket when there are twelve or fewer; the
  row sparkline covers the last 24 turns and a one-turn conversation draws
  a flat line. Every Analysis page, Tools and Artifacts explain their
  columns in a `?` help modal (`components/help-dialog`, `sp-help.js`)
  instead of a paragraph at the page foot.

- Analysis leads with the deterministic record. A `conversation_facts` rollup
  (schema `45_conversation_facts.sql`, migration 085) holds one row per gateway
  conversation — client and attestation, models, turns, tokens by kind, cost,
  latency percentiles, tool calls by ledger state, artifacts, safety findings,
  governance decisions, hook prompts and skill invocations — kept current by
  the new `conversation_rollup` job. `/admin/analysis/conversations` reads it
  with KPI sparklines, three charts on one axis and an eight-way breakdown;
  the new `/admin/analysis/conversations/{context_id}` shows every plane of
  one conversation (turn ledger, tool ledger, governance, safety, skills with
  the marketplace version served). `/admin/analysis/skills` adds marketplace
  adoption (entitled → installed → active, by host) and a per-skill record;
  the skill page splits invocations by model, client, group, project, person,
  version and outcome. `sp-chart.js` adds hover crosshairs and legend toggles
  to the server-rendered charts.

- The Projects listing is finished: twelve columns on one unwrapped header
  line, a plain name cell, the report as an icon action, and a printable
  project report (`/admin/projects/<id>/report`) that counts its sections
  with the `len` helper, names members on session rows and paginates across
  sheets — `10-print.css` lets the console shell's viewport-high flex box
  flow for every page instead of clipping to one.
- The UK sales band is rebuilt as key-account intelligence
  (`services/plugins/astound-sales-uk`, plugin 3.0.0): two connector
  building blocks (`salesforce_account_search`, `google_workspace_search`,
  gated in `rules.yaml` to people who have connected the server), four
  report skills that call them by recipe name (Client 360, account status,
  suggestions, pipeline and renewals review), the three older discovery,
  prep and research skills, and `install_sales_artifacts`, which places the
  `uk-client-report` Cowork dashboard in the library; `uk_sales_client_report`
  is retired in its favour.

### Changed

- Builds against published core 0.56.0: every core pin in both workspaces is
  0.56.0, `bridge/CORE_REF` is `v0.56.0`, and the `[patch.crates-io]` blocks
  in `Cargo.toml` and `tests/Cargo.toml` are commented so the three lockfiles
  resolve the registry crates.
- The core pin moves on to `next` `297bd3126` (`bridge/CORE_REF`),
  which carries the two halves of the internal-MCP 503 fix that pair with
  this release: the proxy reconciles a `services` row whose port was written
  under a different `services.port_offset` to the port this instance
  actually spawned, and the scheduler treats a sidecar whose process is
  alive but whose port stays dead past a 45 s startup grace as crashed and
  restarts it instead of holding it in `starting` forever.
- The `systemprompt` control plane is a first-class connector for admins.
  A generic provider whose service declares `oauth.required` with scopes and
  no `connector:` block is *session-attested*: its authentication is the
  caller's own attested session, not a separate OAuth grant.
  `Entitlement.permits` checks the service's `oauth.scopes` against the
  caller's roles, so an admin sees it **Connected** (`auth_method`
  `session`, **Test connection** probes the session scope, MCP reachability
  and the tool list) and a plain user sees it under "Nothing to do" with
  "Not open to your account" — it no longer reads "Signed in with your
  account, automatically" (`services/connector_accounts.rs`,
  `services/connector_oauth/config.rs`, `handlers/ssr/ssr_connectors_cards.rs`,
  `storage/files/js/services/connector-labels.js`).
- "Ready to publish" has one definition. `services/connector_readiness.rs`
  holds the single predicate (`Connection::readiness()` →
  `NotReady::{NotConfigured, NotEntitled, Status, Unverified}`); the bridge
  manifest's readiness gate and the `connector` access-control band both use
  it, so access control can no longer admit an MCP server the manifest then
  drops (the old `status = 'connected'` query in
  `repositories/users/connector_accounts.rs` is gone).
- The bridge builds against core `next` `d7964e842` (`bridge/CORE_REF`):
  every GUI request answered (the `mount` regression since 0.53.0), the
  wizard stays closed on an upgraded machine, the Windows Claude Desktop
  profile carries the whole policy, the Cowork tick no longer re-syncs every
  30 s on a warning it cannot read, installation evidence is captured for all
  hosts together within a budget, and the MCP probe sends `tools/list` with
  `params: {}` (Google's MCP refused `null`).

- `just build` (and every coordinated recipe) always compiles the current tree.
  `scripts/build-coordinator.sh` lost its "already green for this source
  tree" cache: on 2026-09-18 a bare `cargo build` from another checkout
  overwrote `target/debug/systemprompt` after a coordinated build had passed,
  and every later `just build` returned without compiling while the binary
  on disk was stale — `just publish` then shipped an old asset manifest and
  `just start` served old code against new templates. The one rule now is
  one build in flight at a time, always of the latest source: a concurrent
  caller is told a build is in progress and either attaches (identical
  source) or waits and then runs. Cargo's own incremental cache is what makes
  an unchanged tree cheap. `BUILD_FORCE` is accepted and ignored.

- One judge. `conversation_classifier` is now `conversation_judge`: a single
  structured call per conversation records a title, summary, intent, outcome
  and one 0–100 `completion` score (did the assistant deliver what was
  originally asked) on `conversation_analyses`. **Judge now** on a conversation
  queues a manual verdict that runs even with `evaluation.automatic` off. The
  feedback assessment fact reads that score.

### Fixed

- Analysis layout defects from review: the live chart's `hidden` attribute
  lost to the component display rules so the stretched server plot stayed
  above it (the live modifier now hides plot, gutters and legend); the KPI
  trend sits under the value instead of beside it, where eight-tile rows
  truncated every label; numeric cells no longer clip, breakdown tables lay
  out by content, the skills table has shorter headers and a wider adoption
  grid, x-axis labels never collide with the last one, integer series get
  integer ticks, and the Completed tiles are AI score.
- A connector-backed MCP server dropped from the bridge manifest by the
  readiness gate used to vanish without a trace, which is why a Salesforce
  server that access control had admitted was missing from Cowork with
  nothing in the logs to say so. The drop now emits a structured warning and
  a manifest-trace diagnostic naming the server and the failing condition,
  e.g. `mcp server 'salesforce-dev' was admitted by access control but
  dropped because the connection is not ready (verified_at_null; …)`
  (`marketplace_filter/mod.rs`).
- The `systemprompt-mcp-agent` sidecar could stay alive with no listener on
  any port: it bound `$MCP_PORT` only after profile, secrets, config and
  `AppContext` init, so a hang there was invisible to the supervisor and
  every proxied request failed with 502/503. The listener is now bound
  before that init (a port clash fails at once) and the init runs under
  `MCP_STARTUP_TIMEOUT_SECS` (default 60), exiting non-zero on expiry
  (`extensions/mcp/systemprompt/src/main.rs`).
- The Versions page's **Compare** link is `?days=…&tab=compare…` again; it
  was emitted as `?days=30?tab=compare` and landed on the History tab.
- The export dialog showed all three window fieldsets at once: the
  component-layer `.sp-export__field { display: flex }` outranked the base
  `[hidden]` rule. The hidden state is now declared in the same layer.

- A connector refresh the provider refuses is a reconnect, not an outage.
  Atlassian retires a rotating refresh token with `403 unauthorized_client`
  ("refresh_token is invalid"); `connector_oauth::tokens` treated only
  `invalid_grant`/401 as a rejected grant and everything else as
  `provider_unavailable`, so the account sat in `temporarily_unavailable`,
  every MCP call and every bridge sync retried the same refresh (one revision
  per attempt), the gateway answered `/api/v1/mcp/atlassian` with
  `503 … token accessor returned status 502` and nothing was logged. Every
  4xx token response, and any `error` body, now retires the grant
  (`reconnect_required`, the OAuth error code in the message); only a 5xx, a
  429 or a transport failure is an outage. The token request and every
  recorded grant failure log under `target = "connector_oauth"` (provider,
  status, OAuth error code and description — never a token or body), and an
  account in `temporarily_unavailable` is held for 30 s after its last
  attempt before the provider is called again; **Test connection** always
  goes through. `connector_credentials::lock` returns `LockedGrant` with the
  row's `updated_at`.

### Removed

- The four-criteria session judge (`evaluation_queue`, `evaluation_runs`),
  its attribution views, the hourly AI evaluation report, the scorecard, the
  `/admin/analysis/evaluation/*` pages, `services/evaluation/`, the session
  page's Evaluation panel and `POST /admin/sessions/{id}/evaluate`, and the
  snapshot-based Skills portfolio (`/admin/analysis/skills.json`,
  `portfolio-live.js`). Migration 085 drops the tables.

- The India marketplace (`astound-india-dev`, 34 skills) is a kit:
  `Astound-Digital/sfscore-claude-india-kit`, seeded with `just kit-export` and
  published to GHCR by its CI; the ids left `services/` and `rules.yaml` owns the
  entitlement as `owner: bundle:india`. `sfnext-claude-dev-kit` was brought to
  the same contract (no access block, instance MCP ids, channel-publishing CI,
  rotated signing key). Both profiles follow the kits' `stable` channels;
  `docs/kits-on-another-instance.md` is the runbook for a separate deployment
  and `requirements.txt` lists the tokens and secrets the Astound team provides.

## 0.55.1 — 2026-09-18

Built against the published core 0.55.1 (`bridge/CORE_REF` = `v0.55.1`). 0.55.0 was released but
never served: its image crash-looped on production because core 0.55.0 had rewritten the text
of migration 008 (`artifact_narrow_waist`) after the 2026-09-17 11:16 UTC preview deploy from
`next` had already applied the original, and the migration runner refused the checksum
mismatch (fail-closed, as designed); the machine was rolled back to the 0.54.0 image
(≈ 23:48–00:03 UTC). Core 0.55.1 restores 008 to its applied text and carries the corrections
as migration 012 (`artifact_source_repair`); `InvocationSkillIdentity` gains
`marketplace_hash`, which this repository's projection already emitted.

### Fixed

- Production runs 0.55.1 (the 0.55.0 image was never healthy) — see the release note above.

## 0.55.0 — 2026-09-17

Built against the published core 0.55.0 (`bridge/CORE_REF` = `v0.55.0`): the
`[patch.crates-io]` blocks are commented out in both workspaces and the pins name the
published crates. Core 0.55.0 ingests every tool result as one artifact per MCP call, claims
the gateway intent for an in-process execution atomically, purges users with their rows, and
runs the services refresh in-process (`ServicesRefresh::run(actor)`).

### Breaking

- **Console access is marketplace participation.** Only `admin` and `platform_admin` see the
  instance unscoped; `project_manager` is an entitlement role with no console tier (it lands on
  `/admin/profile` like `developer` and `knowledge_worker`). Everyone else reaches the console
  through a group or project allow rule on a marketplace in `rules.yaml` and sees Analysis
  (Conversations, Versions) and Platform (Code sync) narrowed to what that participation names;
  the header id lookup lands on detail pages, which 404 an owner outside the caller's view.
  The admin HTTP contract baseline is re-recorded accordingly.
- The candidate editor and revision comparison (`/admin/analysis/revisions/{id}/edit`,
  `…/compare/{candidate}`) are gone with core's experiment engine; a revision page shows the
  verified bytes and provenance and offers the bundle and file downloads.

### Added

- **Platform**: `/admin/configuration` lists every kind of configuration the instance loads with
  its source, hash, mode and sync state; `/admin/sync` (Code sync) keeps the sources and adds
  the zip export, the staged import preview (`POST /api/public/admin/sync/import`, a preview
  page, an apply per plane, a discard) and a history read back from `user_activity`; the
  sync-plane card renders as `?tab=sync` on the access-control, groups, gateway-policies,
  gateway-routes and governance pages. Every plane — access control, groups, gateway policies,
  gateway routes, governance chain — has drift, apply (insert-only / overwrite / scoped) and
  export; a participant applies the access-control plane narrowed to their own marketplaces.
- Gateway routes are database-backed (`gateway_routes`, migration 080): the `/admin/gateway`
  editor writes the table and regenerates `services/ai/gateway.yaml`; `/admin/gateway/policies`
  edits the live policy table (quota windows, safety scanners) with a quotas page and the
  calendar-month window job; `/admin/system/observability` shows and tests the OTLP export.
- Artifacts are a first-class entity: every tool result from Claude Code, Cowork, OpenCode or
  the gateway is one linked artifact, listed at `/admin/artifacts`, counted on the session page
  beside tool calls, and joined to the MCP execution and the governance decision through
  `tool_use_id`, `trace_id` and `mcp_execution_id` columns on `plugin_usage_events`
  (migration 075). An oversized MCP passthrough result is stored whole and the model receives
  a pointer to it instead of a truncated table.
- Analysis: `/admin/analysis/conversations` (the `conversation_classifier` job: purpose, outcome,
  summary, tags and skills per quiet conversation), the session evaluation engine
  (LLM-as-judge per criterion, async, host-agnostic; `/admin/analysis/evaluation` with
  **Evaluate now** / **Re-evaluate**, per-criterion **Re-run**, queued closed sessions, and
  `evaluation.automatic` in the profile), the evaluation report, marketplace versions keyed
  on their content hash (`marketplace_versions`, migration 071) with a compare and
  distribution tab, and per-skill pages under `/admin/analysis/skills/{skill}`.
- Every AI request is stamped with its group/project scope at request time
  (`ai_request_scopes`, migration 078) so spend and usage read the scope that applied rather
  than current membership; `organization` and `role` quota subjects are registered and
  `quota_fault_mode` is closed.
- Connectors: `/admin/connectors` and `/admin/connect` replace the settings panels;
  `google_drive` (Agent Search over Drive, Gmail, Calendar and People) replaces `google_rag`.
- `deploy/salesforce/`: the Salesforce side of the connector as source. One External Client
  App (`Systemprompt`) is created in the source org (Astound US), retrieved into an SFDX
  project and built into a 2GP managed package that every other org installs; subscriber orgs
  resolve to the source org's consumer key, so the gateway holds one
  `salesforce_mcp_client_id` / `salesforce_mcp_client_secret` pair for all of them. The README
  is the runbook, proven first on the Developer Edition org (`salesforce-dev`).
- Session evaluation can be started from the console: **Evaluate now** / **Re-evaluate** on a
  session page (`POST /admin/sessions/{id}/evaluate`, with a per-criterion **Re-run** on each
  score card), and **Queue closed sessions** / **Run pending now** on `/admin/analysis/evaluation`.
  A click runs the judge inline and answers when the runs are recorded; the rows carry
  `trigger = manual` and `requested_by = <admin>` (migration 077), while the judge call itself
  is still made as the job actor so it never counts against the person who clicked.
- `evaluation.automatic` in the profile decides whether closed sessions are queued without a
  click (production: `true`; default `false`). With it off the `session_evaluation` job only
  drains what a click queued, so a run that died mid-way still completes.

- `deploy/salesforce/`: the Salesforce side of the connector as source. One External Client
  App (`Systemprompt`) is created in the source org (Astound US), retrieved into an SFDX
  project and built into a 2GP managed package that every other org installs; subscriber orgs
  resolve to the source org's consumer key, so the gateway holds one
  `salesforce_mcp_client_id` / `salesforce_mcp_client_secret` pair for all of them. The README
  is the runbook, proven first on the Developer Edition org (`salesforce-dev`).
- Session evaluation can be started from the console: **Evaluate now** / **Re-evaluate** on a
  session page (`POST /admin/sessions/{id}/evaluate`, with a per-criterion **Re-run** on each
  score card), and **Queue closed sessions** / **Run pending now** on `/admin/analysis/evaluation`.
  A click runs the judge inline and answers when the runs are recorded; the rows carry
  `trigger = manual` and `requested_by = <admin>` (migration 077), while the judge call itself
  is still made as the job actor so it never counts against the person who clicked.
- `evaluation.automatic` in the profile decides whether closed sessions are queued without a
  click (production: `true`; default `false`). With it off the `session_evaluation` job only
  drains what a click queued, so a run that died mid-way still completes.

### Changed

- Salesforce orgs share one OAuth callback, `/api/public/connectors/salesforce/callback`. The
  packaged app's callback list is fixed in the source org, so per-org callbacks would need a
  source-org edit for every new org; instead the consent `state` carries the server id as a
  prefix (`salesforce-uk.<random>`) and the shared callback recovers the org from it before
  consuming the same user-bound state row as before. `client_id_secret` / `client_secret` in
  `services/config/salesforce-orgs.yaml` are now optional and default to the shared pair. The stored
  `resource_name` of a Salesforce grant is the instance URL Salesforce reports at consent
  (`urls.custom_domain`), the key a one-to-many client connector will use later.
- The single `salesforce` MCP server is replaced by one server per org: `salesforce-us`,
  `salesforce-uk` and `salesforce-dev` (`services/mcp/`, `services/config/salesforce-orgs.yaml`,
  `services/access-control/rules.yaml`, the plugins, marketplaces and kit manifests that
  named it). The US and UK My Domains are `REPLACE-…` placeholders until the orgs are wired up.
  Every external server's nominal `port` is now distinct: the loader checks uniqueness across
  external servers too, so three orgs on `5042` refused to boot.

### Fixed

- Every user-keyed extension table references `users(id) ON DELETE CASCADE` (migration 082);
  migration 083 deletes the rows earlier deletes had orphaned, validates each constraint so an
  upgraded database matches a fresh install, and drops `idx_mcp_artifacts_mcp_execution_id`,
  which core 0.55.0 removed from its schema without a migration.
- A Claude Code session is one trace: hook rows fold into the gateway session; MCP execution
  ids and session-less requests resolve on the request and trace pages.
- An uploaded sync archive that names an absolute path is refused on the raw name (`zip`
  relativises the leading slash); a zip the reader rejects is a typed 422
  (`AdminError::Archive`). A governance chain hashes its params without the id and switches,
  so an export that spells out an inherited mode round-trips to the same declared hash.
- A gateway-routes extra_headers column that does not decode is a decode error, not a route
  with no headers; the policies export header names the `governance_bootstrap` loader.
- The Salesforce org registry moved from `services/salesforce/orgs.yaml` to
  `services/config/salesforce-orgs.yaml`. Core's services bundle copies only its allow-listed
  directories into the composed tree the server actually reads, and `salesforce/` was not one of
  them, so the registry had loaded empty (`salesforce_orgs_loaded orgs=0`) on every boot since
  bundles arrived — every org showed as not configured.

- Every `// lint-ok:` gate exemption and every `#[expect(clippy::…)]` in production code is
  gone, by fixing what each one excused. `AdminError` gains `UpstreamFailure`, `Invalid` and
  `Refused` variants (and `upstream` / `invalid` constructors) that carry the typed cause
  instead of a `format!`-flattened message; `MarketplaceError::Crypto` carries its source and a
  `SecretEnvelope` variant names the variable whose stored nonce or plaintext is malformed;
  `ExtensionConfigErrors` entries can carry a source, so a blog config that fails to read or
  parse is reported with the underlying error rather than a stringified copy; the MCP server's
  CLI runner has a typed `CliError` projected onto rmcp's wire error once.
- SSR handlers take one `Page` extractor for the template engine, user and marketplace
  contexts instead of three `Extension`s; the hook handlers take `TrackDeps` / `GovernDeps`
  the same way. SSO start and callback, dev-login redemption and both governance hooks return
  `Result<_, E>` where `E: IntoResponse` is the flow's own failure channel (`LoginRedirect`,
  `DevLoginRejected`, `Unavailable`, `HookVerdict`) instead of a bare `Response`.
- The active analytics tab is serialised from the tab enum (`ActiveTab`) rather than stored as
  one bool per tab; the analysis window bounds are a `WindowBound` newtype that owns its date
  round-tripping; `SourceCard` is assembled by constructors rather than an eight-argument
  function; the numeric casts scattered across display code all go through `numeric`.
- `check-http-errors.sh` no longer honours `lint-ok:` markers, and its untyped-response rule
  applies to `async fn` route handlers only — a synchronous `-> Response` is a renderer with
  nothing to type.

### Removed

- The never-called repository functions kept "for the internal fork" (`compute_effective_permissions`,
  `list_user_marketplace_overrides`, `list_user_management_aggregates`,
  `list_user_runtime_aggregates`), the no-op `authz::{group,project,salesforce}::invalidate`
  and `AdfsConfig::mapped_groups`. `dashboard::list_events` is `get_events_page`.

## 0.54.0 — 2026-09-16

Built against the published core 0.54.0 (`bridge/CORE_REF` = `v0.54.0`). Core
0.54.0 is a breaking release: the evaluation domain (`systemprompt-evaluation`,
`Profile::evaluator`, `admin evals`, every `Eval*Id`, the `/api/v1/campaigns*`
routes and the `evaluation_supervisor` job) is deleted outright, the OAuth
dynamic-client-registration path is hardened, `RequestOrigin` carries the
client attestation tier, and MCP connectors gain fields. This release finishes
that removal on the astound side and carries everything banked on `next` since
0.53.0; the `[patch.crates-io]` blocks are commented out and the pins name the
published crates.

### Breaking

- **The evaluation engine is gone.** Core 0.54.0 deletes its evaluation domain, so this
  repository drops everything that consumed it: `services/evaluations/` (every campaign,
  experiment and fixture definition), `deploy/evaluator/` and `scripts/evaluator/` (the
  pinned native-client runner images and probes), `extensions/evaluator/`, the
  `evaluation-fixture` MCP entry in `services/config/`, the `evaluation_supervisor` entry in
  `services/scheduler/config.yaml`, and the admin pages `/admin/analysis/campaigns` and
  `/admin/analysis/evaluations` with their launch, holdout, approval and report actions
  (`handlers/ssr/analysis/{campaigns,campaign_*,experiments*}.rs`, `routes/evaluation_state.rs`).
  Analysis observes, compares and measures skill versions; it no longer turns a production
  invocation into an evaluation case. Migration `069_drop_reviewed_production_failures`
  drops the only astound table that referenced core's `eval_resource_revisions` and
  redefines `expire_feedback_raw` without it; `070_drop_eval_session_binding_hooks`
  drops the orphaned `capture_feedback_traffic` trigger function and the always-true anti-joins that excluded evaluation traffic from the feedback facts. Core's marketplace migration
  011 drops the `eval_*` tables themselves, so an installed profile must not carry an
  `evaluator:` block (core now rejects it as an unknown field) — the production profile
  never did. Publication review (`/admin/analysis/publications`) now rests on human
  evidence alone; the attestation fixture is deleted with the engine.

### Added

- Client attribution on every conversation surface is evidence-tiered. Core `next` records
  `ai_requests.client_attestation` (`host-token`, `bridge-secret`, `declared`, `native-marker`,
  `user-agent`, `none`) beside `client_kind`, plus an `ai_request_client_evidence` row with what
  the wire carried; `client_kind` gains `pi`. Migration `067_client_attestation` carries the
  column through `conversation_requests`, `conversation_metrics_for` and `conversation_rollups`
  (each dropped and recreated, as `063` did). The client chip on `/admin/sessions`,
  `/admin/contexts`, `/admin/history`, `/admin/conversations` and the user detail Usage tab
  now encodes the tier as its tone — `accent` "Attested by bridge host token", `info` "Declared
  by client", `muted` for a native marker, a bare User-Agent or no evidence — with the tier
  name as the title, so a Claude Code chip the bridge vouched for and one only a User-Agent
  claimed no longer look the same. The "By person" client list carries the strongest tier seen
  per client. `docs/gateway-routes.md` points at the hosted contract (`/documentation/services/gateway`,
  "Client attribution"), which is where a direct client learns to declare itself with
  `x-systemprompt-client`.

- **`/admin/sync` — "Code ↔ Instance"**, one sync system for every declared service,
  local and external (Platform → Sync; `/admin/access-control/sync` redirects here).
  A **source** is where declarations come from, each with a content hash: `base` is
  this repository's `services/` tree (hashed with core's own bundle algorithm, so the
  number equals the published base bundle's `content_hash`) and `bundle:<name>` is each
  remote kit the profile pins — pinned reference vs active digest, version, content hash,
  fetch time, what it owns, provenance (`fetched` / `last_good` / `bundled_fallback` with
  the error), and badges `in step` / `pinned ≠ active` / `following a tag` / `restart
  pending` / `kit declares access`. A **plane** is what a source's declarations project
  into the database — `access_control` today; `groups` and `gateway_policies` are shaped
  for (`repositories/sync/registry.rs`) and not built — with a declared hash, the last
  apply (hash, when, by whom, mode) from the new `sync_state` table (migration 065), drift
  totals, the three directions (Insert only · Overwrite from code · Export) and the drift
  table. **Refresh sources** proxies core's `POST /api/v1/admin/services/refresh?restart=true`
  with the caller's own session, so no token is minted. API:
  `/api/public/admin/sync/{status,planes/{id}/drift,planes/{id}/apply,planes/{id}/export,sources/refresh}`.
  Doc: `/documentation/services-sync`.
- **Kits own content; this repository owns access.** `rules.yaml` entities accept
  `owner: bundle:<name>` for a marketplace, plugin or skill that arrives in a remote
  bundle: the id may be absent until that bundle is active (reported on the sync page as
  *awaiting its bundle*, not a boot failure), the services gate accepts it without a local
  definition, and the export carries it back. `marketplace/astound-europe-dev` is declared
  this way. A kit that carries its own `access:` block is flagged on its Sources row and
  the rows it wrote (`source = bundle:<name>`) show as *bundle* orphans an Overwrite
  deletes.
- **Kit template and exporter.** `deploy/kit/` holds the runbook
  (`README-INTEGRATION.md`), the `publish-bundle.yml` workflow (import → validate against
  the base bundle → sign → publish to GHCR → print the digest), the two sidecar templates
  (no `access:`), and `known-kits.json`, the one registry `just services-pin` and the e2e
  seed both read. `just kit-export <marketplace> <dir>` (`extensions/cli/kit-export`, a
  developer tool like dev-login) writes a marketplace from `services/` as a kit tree using
  core's own plugin bundler and proves it by re-importing it strictly and diffing the
  result against `services/`. `release.yml` now publishes the base services bundle
  (`ghcr.io/astound-digital/systemprompt-astound-base:<version>`, also a release asset)
  that a kit's CI validates under.
- The catalog pages read the **composed** services root (`ServicesRootBootstrap`), so a
  bundled marketplace is listed in the console; writers (the gateway editor) keep editing
  the baked tree.

- **Every skill invocation is attributed, and to the tree that shipped it.** The
  feedback projection stamps each invocation fact with a skill identity — the hook's
  `plugin_id` and `skill`, the marketplace, and the services source (`base` or
  `bundle:<name>`) with that source's content hash (core `NormalizedInvocationFact.skill`).
  The sources and what each owns are recorded at boot in the new `service_sources` /
  `service_owned_ids` tables (migration 066) from the same composition `/admin/sync`
  shows. The Analysis → Skills page now keys its rows and its **Attributed** headline on
  that identity, so a configured skill, a kit's skill and a managed resource all count
  and carry their source hash; **Revision-verified** (proven against a published managed
  resource on the device — the figure Campaigns and Impact cohort on) is shown beside it
  and is unchanged. Rows drill down by `?plugin=&skill=`; the `?resource=` link other
  pages use still works. Facts normalised before this carry no identity until the
  feedback backfill re-normalises them.

### Changed

- The admin sidebar is six collapsible groups — AI activity (opening on Overview), People &
  access, Analysis, Governance, Platform, Account — with exactly one group open at a time
  (the one holding the current page, opened by CSS before `services/nav-groups.js` runs)
  and a "Find a page" search box bound to `/`. The Analysis sub-navigation loses the
  Campaigns and Experiments tabs with the engine. The trace detail page drops its
  waterfall panel and the session, context, device and governance-audit detail pages are
  reworked on the same shell.
- `just deploy-release <version>` is restored (it was dropped by mistake in the `/admin/sync`
  commit while `scripts/deploy-release.sh` survived), and `scripts/sync-release-version.sh`
  no longer expects a `systemprompt-evaluation` pin in `tests/Cargo.toml`.
- `just services-pin <kit> <digest> [profile]` takes the kit name and inserts the
  `services.sources[]` entry when the block is absent (it used to `sed` a commented-out
  block and fail); the image and public key come from `deploy/kit/known-kits.json`.
- The activity entity `access_control` is now `sync`, with the plane in the metadata, so
  every plane's apply/export and the source refresh share one entity kind.

- The analytics **Skills** tab is back at `/admin/analytics?tab=skills`, between
  Models and Tools, reshaped around what a skill actually is. A skill is
  instructions pasted into a conversation and has no cost of its own, so the old
  "measured cost" (the price of the one turn in which the model chose the `Skill`
  tool), the "unattributed" bucket and the by-model table are gone. Each row now
  shows adoption — invocations, slash/tool split, users — and facts about the
  **conversations** that invoked the skill: how many, their gateway requests and
  their spend, labelled as conversation spend and stated to overlap between rows.
  The KPI strip counts every conversation and request once. Rows read the same
  facts as the Analysis section (`analysis_skill_version_events` joined to
  `ai_requests` on owner + `client_session_id`, synthetic and evaluation traffic
  excluded), so the two screens agree; each row links to the Analysis
  conversations for its managed resource, shows what share of invocations resolved
  to a published version through a verified install, and shows its evaluation
  state through core's campaign repository, the one the Campaigns page lists from
  (`not evaluated`, `N active`, or count and latest
  status) linking to Campaigns. `/admin/entities/skills` and `/admin/demo/skills`
  redirect to the tab again.

### Fixed

- The admin front-end gates the release pipeline runs (`web-unit-tests`) pass again
  on the banked admin redesign: dead waterfall, cost-spark and analysis-filter rules
  are deleted, the access-control entity columns and the trace legend's `--ok` key
  have rules, the data-rendered `is-error`/`is-rejected`/`is-warn` trace states are
  exempted, `20-page-access-control.css` and `20-page-groups.css` are split by
  component under the 200-line ceiling, the sync page delegates clicks through
  `services/events.js`, the project-detail empty-state count follows the withdrawn
  commits table, and `docs/profile.schema.json` is regenerated for a core profile
  without `evaluator`.
- The integration and contract tiers follow the banked redesign's deliberate contract
  changes: a lone tool-less request is a side call only in a harness-bound context
  (migration 063), an invocation no device authenticated has no conversation row,
  role rules carry a `justification`, the access plane's export and drift live at
  `/sync/planes/access_control/*`, the trace page's section is "Timeline",
  `/admin/{entities,demo}/skills` redirect with 308, contract principals are real
  UUIDs (a browser session is minted for the id), and the sources refresh proxy's
  by-design 502 without a loopback listener is registered in `KNOWN_5XX`.

- The Skills tab's skill link opened `/admin/skills/<kebab-name>` and 404'd, because
  the hook renders a skill id's underscores as hyphens while the catalog is keyed by
  the id. The catalog link now reverses that (it is the fallback for a skill with
  no verified managed resource).

### Removed

- The Rating column on the Skills tab. `skill_ratings` has had no writer since the
  control-center UI was removed in May 2026 and skill evaluations have not launched,
  so the column could only ever show a dash.
- The code-impact metrics — the analytics Overview's "Code impact" panel (AI lines
  added/removed, committed lines, commits, AI edit operations), the Commits table
  on the user detail Usage tab and on the project detail Usage tab — are withdrawn
  until there is a sound way to measure them. AI line counts were the line count of
  Edit/Write tool inputs seen by the `PostToolUse` hook (a whole-file Write counted
  every line as new), and commits were regex-parsed from `git commit` stdout in
  Claude Code Bash calls, so anything done in another terminal was invisible.
  Neither frame answered "what did the AI produce", and showing them side by side
  invited exactly that reading. The ingestion (`hooks_track/loc.rs`,
  `hooks_track/commits.rs`), the `user_commits` table, the `loc_added`/`loc_removed`
  columns on `plugin_usage_events`, `plugin_usage_daily` and
  `plugin_session_summaries`, and the commit/LOC columns on
  `admin_usage_daily_rollups` are dropped by migration `064_drop_code_impact_metrics`,
  which also redefines `drain_ingestion_outbox` and `expire_feedback_raw` without them.

## 0.53.0 — 2026-09-15

Built against the published core 0.53.0 (`bridge/CORE_REF` = `v0.53.0`). Core
0.53.0 carries three streams this release depends on: the feedback program
(native evaluator adapters for Claude Code, Codex, OpenCode and Hermes under one
container supervisor, device-scoped consumer credentials with installation
receipts and session bindings, marketplace inventory with complete Git bundle
verification, analytics rebuilt on durable outbox facts, projections and
snapshots with privacy-coordinated retention, and a bridge that enrols a device
and keeps a bounded feedback outbox); review-2 wave 1 (a typed, I/O-free shared
layer, a fail-closed extension registry, a bridge without the mTLS provider);
and review-2 wave 2 (`verify-full` TLS, typed foreign-key drift, RAII advisory
locks, an injected governance engine, owner-bound agent tasks, authz on proxied
MCP identities, refusal of unpriced models, and the headline security fixes —
OAuth open redirect, MCP anonymous fallback, gateway rate limiting, OTLP
authentication, JWT lifetimes, reusable approvals). Every commit on `next` since
0.52.0 is recorded below; the `[patch.crates-io]` blocks are commented out and
the pins name the published crates.

### Added

- An organisational skill portfolio and optimisation campaigns on the admin console.
  `/admin/analysis/resources` (and `.json`) lists configured skills, plugins and marketplaces with their
  request-deduplicated cost, tokens, quality and latency, adapted from the authenticated
  hook evidence into core's resource metrics; `/admin/analysis/campaigns` creates, attaches experiments to, launches
  and reports optimisation campaigns — a baseline revision, a candidate, a shared budget,
  paired comparisons and a fresh holdout before any publication — with the policy,
  budgets and comparisons owned by core's evaluation domain and only the catalogue, the
  hook-event adapter, the templates and forms living here. Managed resources and campaigns
  run under the configured system owner's organisational scope while requests keep the
  acting administrator; project managers keep their existing pages and no longer see
  organisational revision and evaluation evidence (those shared authoring routes now
  answer 403 for them — contract baseline re-recorded). `docs/skill-optimization.md`
  states the ownership boundaries, the bounded opt-in automatic development loop,
  and the remaining client-attribution, scalability and paid-pilot acceptance gaps.
- Holdout proposals are reviewed independently of execution admission: a campaign's
  completion page shows each proposal's spec digest and asks the reviewer to confirm an
  independent holdout (`POST .../holdouts/{proposal}`, typed `EvalHoldoutProposalId`)
  before it is admitted, and portfolio baselines can be prepared for a campaign from a
  measured resource.
- Snapshot-fed resource effectiveness. Every figure on the resources page is read from the
  retained feedback snapshots, grouped marketplace → plugin → skill with per-group rollups,
  resolved audience counts (users reached across every marketplace carrying the skill),
  health verdicts (availability faults first, then a failed-request share above ten per
  cent) and an explicit binding action for entries that conflict; campaigns pre-select a
  measured baseline. OpenCode skill use lands in the invocation ledger through the
  bridge-written hook plugin (migration `061_opencode_skill_events`), with the view arm,
  entity linking and clean-client assertions to match.
- The automatic attribution chain. Core issues the device credential at login, grants by
  manifest reach, publishes the latest configured revision every minute and stamps the host
  header where each host's hooks file is written; on this side the manual "prepare
  baselines" step is gone, both analysis pages offer "Sync inventory now"
  (`POST /admin/analysis/inventory/sync`: refresh → publish latest → back), the inventory
  table gains a Published column read from `managed_publications` heads (warn badge when
  the latest capture is not yet published), and the Skills drill-down reads retained data
  only — totals from snapshot contributions, per-resource rollups joined to
  `managed_resources`, per-resource conversations over the normalised facts; the live
  `analysis_skill_events ⨝ ai_requests` query is deleted. The admin MCP tool schema is
  Gemini-declarable (`days` defaults to 7 instead of being nullable, `report` is inlined),
  pinned by a test over every tool the server lists. `ingestion_session_owners` cascades on
  user delete (migration `062_session_owner_cascade`) so `admin users delete` works for
  anyone who ever reported a hook.
- The snapshot portfolio dashboard (`/admin/analysis/portfolio`) renders the retained
  per-day snapshots with coverage, bounded custom-range jobs (keyed by a digest of owner,
  resource and range as the `AnalyticsSnapshotJobId`) and a live resync driven by core's
  durable generation stream (`storage/files/js/services/portfolio-live.js`).
- Feedback ingestion, facts and snapshots. Authenticated hook evidence is ingested through
  durable corrections (`extensions/web/jobs/src/feedback_ingestion`, schemas
  `30_feedback_ingestion` / `31_feedback_projection` / `32_feedback_retention`, migration
  `059_feedback_ingestion`, which also retires `29_skill_version_impact`); the scheduler
  runs `feedback_ingestion`, `feedback_facts_processing` and `feedback_snapshot_processing`
  every five seconds and `managed_inventory_refresh` every minute
  (`services/scheduler/config.yaml`), so the organisational catalogue is refreshed at
  startup and on schedule and raw expiry is coordinated with all-owner snapshot compaction.
- Typed admin-analytics tools on the `systemprompt` MCP server. A production admin session
  tried to answer "which users do real work, and has their prompting improved" and failed on
  every surface — the dashboard is aggregate, the free-form CLI tool made the model discover
  flags by trial (fifteen `--help` calls, `--until` and `--export` invented, the existing
  `--user` never found), and one `infra logs audit` came back as a 400 KB single line. The
  server now carries `usage_by_user`, `request_log` (since/until/user, cursor-paged),
  `conversation_audit` (offset/limit/max_chars over one request's transcript) and `users`
  beside the passthrough, each with its flags in a flat, Gemini-declarable JSON schema and
  shelling out to the same CLI so auth, remote routing and the access audit are unchanged.
  The passthrough result is bounded at 64 KiB with a hint naming the narrower query, the
  summary no longer echoes the whole body, `--export` is stripped along with the format
  flags, and a CLI call times out after 120 s instead of hanging the client. The
  `systemprompt_cli` skill teaches the typed tools first, the paging loop and a per-command
  table of the flags that exist; `admin_ai_usage` gains the per-user workflow.
  `scripts/check-skill-cli-flags.sh` (a lint gate) ties every documented flag to the CLI's
  `--help` so the skills cannot drift from core again; `roles.yaml` names `super_admin` on the
  MCP server rule as it already did on the plugin.
- Native evaluator adapters. `deploy/evaluator/` packages pinned runners for Claude Code
  (image digest pinned), Codex (`codex-runner.cjs`), OpenCode (`opencode-runner.cjs`) and
  Hermes (`hermes-runner.cjs`, authenticated custom relay with an isolated runtime token),
  each behind a bounded native relay; `scripts/evaluator/*-native-probe.sh` and
  `native-subnet.cjs` run the isolation probes (native path permissions, parent isolation,
  isolated fixture subnets allocated without pruning) that core's capability registry
  requires before a native target is admitted, and the evaluator capability registry is
  surfaced on the admin console. Exhausted OpenCode process groups are terminated with
  verified cleanup.
- An upgrade gate. `tests/integration/schema-upgrade` restores
  `tests/fixtures/schema/release-baseline.sql` — a schema dump of a fresh install of the
  last release, `extension_migrations` rows included — into an empty database, runs the
  current installer over it, and diffs the resulting catalog against a fresh install of the
  current tree. Every other tier installs the declarative baseline on an empty database; no
  deployed instance is empty, and on 2026-09-14 that second path crash-looped production
  while every gate was green. `just schema-baseline` records the fixture from the local
  Postgres container's own `pg_dump`; `scripts/check-schema-baseline.sh` (lint gate and
  `just release`) refuses a fixture whose header does not name the workspace version, so a
  version bump forces a re-record before the release. Run against a 0.51.0 fixture the gate
  reported three core-side drifts (two missing `UNIQUE` keys, one missing owner-paired
  foreign key), now fixed by core migrations 011 and 012. The fixture now records the
  0.53.0 schema.
- The India BA skills are refreshed to upstream `5efee126` (Markdown-style Jira formatting).

### Changed

- Shared revision pages (revision detail, editing and comparison) require the
  manage permission through the same `require_manage` check the other authoring pages use,
  instead of a console-membership test that let a project manager past the door; the
  contract suite now records the managed-resource routes it exercises.
- `docs/evals.md` adds the verified source attestation to the publication sequence: an
  improvement is committed through the normal source workflow with server-side Git
  verification plus the campaign's evaluation attestation, and changed content requires
  re-evaluation — a score alone cannot authorise publication.
- `reviewed_production_failures` declares its owner-paired composite foreign keys inline
  again, under migration 057's constraint names. Core's installer now applies every
  declarative foreign key after migrations and indexes and skips one an existing constraint
  already provides, so fresh and upgraded databases converge on the same keys; the
  single-column workaround keys stay. The `[patch.crates-io]` blocks in `Cargo.toml` and
  `tests/Cargo.toml` are commented out for this release, every `systemprompt-*` pin is
  `0.53.0` and `bridge/CORE_REF` is `v0.53.0`; `next` re-activates the patch when it moves
  past the published core.
- Marketplace Git credentials are resolved through core's `GitSourceOrchestrator` instead
  of a local resolver, so source verification here runs with the same cleared environment,
  bounded output and deadlines as core's own.
- Sessions are composed from the users repository (`systemprompt::users::SessionRepository`
  / `UsersAiSessionProvider`), following core's move of session lifecycle out of analytics.
- Adapted to core 0.53.0's typed contracts: `EvalHoldoutProposalId` on the holdout
  confirmation route, `AnalyticsSnapshotJobId` on custom-range snapshot jobs,
  `AnalyticsWorkerId` on the facts and snapshot workers, a typed `CallId` on
  `DecisionAudit`, `SkillOptimizationOrchestrator::new(managed, evaluations)`, pooled
  handles, injected governance and fixture admission; the root `.sqlx/` cache carries core
  0.53.0's queries.

### Fixed

- The bridge builds again on macOS and Windows. Core 0.53.0 replaced `MarketplaceItem::new`
  with a builder; the Astound marketplace source (`bridge/src/registry.rs`) is the only
  bridge code this repository compiles on the GUI targets, and the Linux gates never see it.
  `just clippy` now also lints the bridge for `x86_64-pc-windows-gnu` on Linux, so the
  next such break fails the Gates run instead of the release job.
- Every managed MCP server in `services/mcp/*.yaml` declares `tool_policy: allow`, and the
  header comments plus `docs/CONFIGURED-CONNECTORS.md` no longer describe an absent key as
  "allow". Core 0.53.0 makes the key mandatory — a server without it is withheld from the
  signed bridge manifest and fails boot validation — so without this the deployment would
  refuse to start. `allow` keeps today's effective behaviour.
- Reporting privacy is fenced before initialisation and across owners: a merge or deletion
  waits for pending reporting evidence for every owner, not only the first one prepared, and
  raw feedback expiry expires the reporting evidence with it (migration
  `060_reporting_privacy_retention`).
- Suggestion reservations are atomic and the human approval lifecycle is exposed, so two
  concurrent reviewers cannot both reserve one development-only suggestion.
- The snapshot portfolio HTML survives wide aggregate values (totals no longer overflow
  the row template), snapshot-only portfolio metrics and bounded inventory pages are
  retained rather than dropped when an entry has no live counterpart, and fallible
  projections on the admin pages surface as errors while valid evidence is preserved.

## 0.52.0 — 2026-09-14

Built against the published core 0.52.0 (`bridge/CORE_REF` = `v0.52.0`).


### Added

- Evaluation is a supervised experiment lifecycle instead of the cron loop: shared budget
  accounts, pure preflight estimates, owner-scoped baseline capture, revision history and file
  comparison, exact skill candidate authoring, verified revision bundle export with cost
  boundaries, and reviewed publication of managed resources with reconciliation and withdrawal
  (`/admin/managed-resources/*`, `/admin/analysis/impact` and `/admin/analysis/publications`,
  migrations 056–057). The evaluation fixture MCP serves deterministic evidence to evaluator
  executions through a closed operation set and is denied to administrators in the
  access-control rules; the execution-scoped relay carries timeouts, a header allow-list and
  tracing, and `just evals-relay` runs it against this clone's gateway.
- Skill use is measured from durable ingestion evidence (`/admin/analysis`, migration 054):
  statusline sessions are validated for identity, owners are isolated, and native sessions
  interrupted mid-ingest are recovered (migration 055).
- `services/governance/config.yaml` declares the installation's secret signatures explicitly
  (GitHub classic, fine-grained, OAuth and App tokens; Anthropic, OpenAI and Google API keys;
  PEM private keys; structured `secret`/`client_secret` fields) because core 0.52.0 ships no
  built-in credential patterns — an installation without this section scans for entropy only.

### Changed

- The admin extension uses typed identifiers end to end: `GroupId` and `ProjectId` (declared
  through a local `web_define_id!`), and core's `PluginId`, `CallId`, `McpServerId`,
  `McpExecutionId`, `RouteId` and `MarketplaceId` replace the stringly ids in repositories,
  handlers, scope queries and page views; `ScopeQuery` names its container with a
  `ScopeTarget`. The unused `requirements-model` crate is removed.
- Built against the published core 0.52.0: both workspaces pin `0.52.0`, the
  `[patch.crates-io]` blocks are commented out and `bridge/CORE_REF` is `v0.52.0`, so the
  bridge and the server resolve to crates.io rather than the sibling checkout.
- `just prepare` is single-flight through the build coordinator and never writes the tracked
  `.sqlx/` in place: every `cargo sqlx prepare` pass lands in a scratch directory beside the
  cache, the passes are unioned there, and one rename replaces `.sqlx/` only after every pass
  succeeded. The `tests/.sqlx` symlink is parked for the tests pass and restored by the trap;
  a run killed with SIGKILL leaves the previous cache parked at `.sqlx.prepare-parked`, which
  the next run recovers first. `scripts/check-sqlx-cache.sh` now fails if `tests/.sqlx` is not
  a symlink to `../.sqlx` or a parked cache is left behind.

### Fixed

- The analysis facts query no longer excludes judge traffic through `eval_judge_calls`: core
  0.52.0 (evaluation migration 010) drops the standalone judge-run tables, so the predicate
  would have failed the first `/admin/analysis` load after the upgrade. Judge inference is
  already reserved through `eval_session_bindings`, which the query still excludes.
- The 0.52 preview failed to boot on production: the declarative schema for
  `reviewed_production_failures` carried inline owner-paired foreign keys
  (`(owner_id, invocation_id) → plugin_usage_events(user_id, id)` and the
  `eval_resource_revisions` twin) whose unique indexes only exist after the dependent phase
  and migration 057, and core installs every `CREATE TABLE` before either. On any database
  that lacked the table — production, and a fresh install — statement 50/50 failed with
  "no unique constraint matching given keys" and the server crash-looped; locally it was
  masked because migration 056 had created the table first. The declarative table now
  carries primary-key-backed single-column keys, the owner-paired constraints stay in
  migration 057 for existing databases, and the install was proven on a copy of the
  production schema and on an empty database, twice each.

### Removed

- `independently_metered_tool_charges` (migration 058 drops it) and the "independently
  metered tools" figures on `/admin/analysis/impact`. Nothing in core or this repo prices an
  MCP tool execution, so the column rendered an unmeasured zero as a measurement.
  Request-deduplicated spend is the only cost dimension until a metering source exists.
- The `evaluation_supervisor_registration_anchor` in `src/lib.rs` and its call in `main`.
  Every core job registers through `submit_job!` and none has needed an anchor; core's
  inventory test now pins all twelve built-in job names and looks the supervisor up through
  `inventory::iter`, so a dropped registration fails core CI rather than needing a guard here.

## 0.51.0 — 2026-09-11

Built against core 0.51.0. Everything since the 0.50.0 section is recorded here.

### Added

- Salesforce orgs are declared in a registry, one hosted MCP server per org. Every org is its
  own issuer with its own External Client App, so the connector no longer assumes a single org
  held in three global secrets: `services/config/salesforce-orgs.yaml` names each org's My Domain,
  environment, secret names, optional org id and entitled groups, and each becomes a distinct
  MCP server (`salesforce`, `salesforce-<slug>`). `Provider::Salesforce` carries the server id;
  entitlement is group-scoped per org and enforced on the profile listing and the start, callback
  and token endpoints; `organization_id` from userinfo is checked against a declared `org_id`, so
  a consent in the wrong org is rejected. `salesforce_user_identities` is keyed
  `(user_id, provider)` so JWT-bearer pre-authorization maps one Username per org (migration 053),
  and `POST /api/public/admin/connectors/{provider}/reprovision` resets every account on one org
  after a sandbox refresh (contract baseline: +1 row). A missing secret surfaces on the profile
  page as `not_provisioned` rather than failing boot. Salesforce DX is out of scope.
- The Vertex catalog is served by discovery. At boot the loader merges every Vertex model the
  core rate card prices into the `vertex` / `vertex-maas` providers, the bridge profile and
  `/v1/models` advertise the whole catalog to every host (Claude Desktop excepted), and the daily
  `vertex_discovery` job is scheduled. The three-way rule — published and priced = served;
  published, unpriced = reported; priced, unpublished = reported — is documented, and a unit test
  proves the full rate card validates against `gateway.yaml` and matches a route.
- Native Windows Claude Code can enrol through the gateway: PowerShell setup, routing,
  verification and disconnect instructions are published, and the bridge tests cover the path.
- The India BA marketplace skills are refreshed from their private source repository
  (`scripts/india/import-skills.py`, `skills-inventory.json`), and CI runs the importer checks.
- A lint gate fails when a tracked Dockerfile or workflow names a `systemprompt-mcp-*` binary no
  manifest declares, or a root-Dockerfile `COPY` source git does not track
  (`scripts/check-dockerfile-paths.sh`). Nothing in the per-push tier builds the image, so the
  0.50.0 release was the first thing to notice the two removed extensions.

### Changed

- The `vertex` endpoint is the global location — Gemini 3.x is global-only and us-central1
  returned 404 for every call — and the explicit catalog is the currently supported set:
  `vertex-gemini-3.8-flash` (default), 3.5-flash and 3.5-flash-lite on `vertex`;
  `qwen.qwen3-coder-480b`, `zai.glm-5`, `zai.glm-5.2` and `openai.gpt-oss-120b` on `vertex-maas`.
  The 2.5 family and the seven MaaS models deprecated 2026-07-21 are no longer declared; the core
  rate card keeps them priced with retirement dates, so discovery serves them until 30 days before
  and then withholds them without an edit here.
- Every microdollar cell in the admin cost report carries a `_usd` sibling and the dashboard KPI
  row is fed from metrics that were always empty; the admin skills name the Confluence search
  tools, count `data.issues.length`, treat an absent `duedate` as unset and re-read on every run.
- `fetch-remote-downloads.sh` sources the bridge artifacts from the GitHub release first and the
  live host only as a fallback, so a bad artifact can no longer survive every subsequent deploy.
- The evaluation experiment tests read the schema from `EvaluationExtension::schemas()` instead
  of `include_str!` against the patched core tree, so the suite builds against published crates.
- Two stray screenshots and two stray notes (`evals.md`, `issues.md`) are gone from the repo root.

### Fixed

- Both Vertex endpoints named a personal Google Cloud project literally, and Vertex echoes the
  project id in every IAM error the gateway relays, so a third-party developer saw it when the
  deployment's own service account was refused. The endpoints carry `{project}`, filled at
  dispatch from the service-account key; core refuses a literal id at boot.
- The release image no longer builds or copies the removed knowledge-bank and
  requirements-workflow artefacts, and the release smoke no longer asserts the removed binary —
  the two failures that stopped the first 0.50.0 release runs.

### Operator notes

- **Core 0.51.0 removals.** The A2A push-notification config methods, the
  `pushNotificationConfig` field on `message/send` / `message/stream`, and the
  `task_push_notification_configs` table (core migration 011) are gone. This instance ships no
  A2A agents and nothing here referenced them; the only trace is five stale entries in the root
  `.sqlx/` cache, dropped by the next `just prepare`.
- **Managed-MCP tool policy.** Core 0.51.0 defaults every bridge-managed server's tool policy
  to `allow` (`*: allow` in the manifest): the governance chain already judges every call, so the
  client's per-call prompt is off. No `services/mcp/*.yaml` here sets `tool_policy`; add
  `tool_policy: prompt|deny` under a server's `deployment:` to opt it back into confirmation.
- **Two copies of the core shared crates in `tests/Cargo.lock`.** `tests/unit/bridge` depends on
  `bridge/`, which depends on the unpublished `systemprompt-bridge` by path, so the tests lockfile
  resolves `systemprompt-{models,extension,identifiers,traits,provider-contracts}` once from the
  registry and once from `../systemprompt-core`. Both are 0.51.0 and nothing mixes them today; a
  test crate that takes a type from both will fail to compile, not misbehave.
- **`services/config/salesforce-orgs.yaml`** is new and required for the Salesforce connector; each
  declared org needs its own secrets provisioned before the org shows as anything other than
  `not_provisioned`.
- **`vertex_discovery`** runs daily and needs the Vertex service-account secret; a published,
  unpriced model is a log line, not a served model.

## 0.50.0 — 2026-09-10

Everything since 0.47.0 is recorded here: the `v0.48.0` and `v0.49.0` tags were cut from this
line without their own sections, so their entries appear under this heading.

### Added

- The Europe development marketplace can arrive as a fetched bundle. `astound-europe-dev`, its
  plugins `astound-europe-storefront` and `astound-europe-delivery`, and their ten skills are
  authored in [Astound-Digital/sfnext-claude-dev-kit](https://github.com/Astound-Digital/sfnext-claude-dev-kit)
  in Claude Code marketplace format, published by that repository's CI as an ed25519-signed
  services bundle on GHCR, and composed into the running services tree at boot when a profile
  carries a `services.sources` entry for it. Composition is by id: a marketplace, plugin or skill
  id present in both `services/` and a bundle fails the boot naming both sources. **This release
  ships with no `services.sources` block in either profile**, so nothing is fetched at boot;
  `just services-pin <digest>` restores the block once a bundle is published. See
  `docs/sfnext-marketplace.md`.
- The admin console states the running release at the foot of the sidebar, ruled off below
  Help & docs, replacing the Discord link. The number is the crate version the workspace inherits
  from the release pin, so it cannot drift from the release actually serving the page.
- Evaluation: owner-scoped APIs store immutable case/rubric/dataset inputs and queue frozen
  client/model comparisons with transactional budget accounts; admin APIs enroll and revoke
  evaluator workers and upload immutable workspaces with same-origin checks and non-cacheable
  credential responses; a pinned native-client evaluator image, `just evals-up`, `evals-probe` and
  `evals-down` give an isolated local evaluation database and offline probes. Worker assignment,
  event transport, expiring execution capabilities, rotation, environment isolation, revocation and
  provider-bound admission are covered by PostgreSQL and HTTP tests. Client workers, authoritative
  request accounting and the improvement dashboard are not yet connected.
- Dashboard query regression tests and disposable-database SQL/HTTP benchmark tooling document
  pagination, ownership, time-window behaviour and scaling limits.
- Public documentation separates supported workflows from unfinished evaluation work; internal
  diagnostics and planning are archived locally, and test/import data lives with its consumers.

### Changed

- Builds against the published core 0.50.0 from crates.io. Both `[patch.crates-io]` blocks are
  commented out, `bridge/CORE_REF` is `v0.50.0`, and all three lockfiles resolve the core crates
  from the registry. `bridge/Cargo.toml`'s `systemprompt-bridge` stays a path dependency: that
  crate is unpublished, so it follows the sibling checkout rather than the registry.
- Adopted core 0.50.0. `SecretsBootstrap::init` and `try_init` are `async`, so every caller
  awaits them; `AppPaths::from_profile` takes the active services-root override
  (`ServicesRootBootstrap`), which is what lets a fetched bundle become the running services
  tree; every authz rule writer stamps `access_control_rules.source`, so bundle-ingested rules are
  pruned only within their own bundle and never overwrite a dashboard-authored rule;
  `gateway.quota_fault_mode` selects what the gateway does when it cannot evaluate a quota window
  or read its policy row; and the profile JSON schema is regenerated for the new `services` and
  `secrets` keys.
- Adopted core 0.49.0 on the way: `SubjectAttributeProvider::values_for` and
  `gather_subject_attributes` are fail-closed (`Result<_, AuthzError>`), so the providers in
  `extensions/web/admin/src/authz/` propagate a database failure instead of treating it as "this
  user belongs to no group or project". This closes a path on `/v1/messages`: the gateway's
  `RouteEntitlementGuard` resolves route entitlement through `authz::subject_attributes_for`, and
  a lookup failure previously reached `resolve()` as an empty attribute set rather than a denial.
- Outbound HTTP that a caller can influence runs on core's guarded client, whose DNS resolver
  re-checks every resolved address against the SSRF block list before a socket opens and on each
  redirect hop. This covers this fork's authz webhook, MCP transports and gateway image fetches.
- The governance decisions log is one row per evaluated call rather than one per policy
  evaluation. Three producers write against a single trace (the gateway prompt gate, this fork's
  authz webhook and core's authz sink), so every request had been three near-identical `allow`
  lines. Each row carries a chain of pills and every evaluation still links to its own audit
  detail; the user column shows a person rather than a UUID and the target column names what was
  decided on. A "Needs attention" band summarises the calls that denied or warned, and
  `attention=1` filters to them. The CSV export keeps the flat row-per-evaluation query and gains
  `trace_id`.
- The `systemprompt` MCP server no longer proxies Atlassian. It wraps only this instance's own
  audit tables; Jira and Confluence are read by the client through the Atlassian connector it
  already holds, and the traffic-light arithmetic moved into the `admin_daily_brief` and
  `admin_critical_projects` skills.
- Marketplaces are consolidated to four (`astound-commons`, `astound-india-dev`,
  `astound-sales-uk`, `astound-super-admin`), five plugins and one daily-brief dashboard; the
  `admin_report` MCP server collapses to brief, projects and costs, and derives the lights from
  them. The contract baseline is re-recorded for the five routes removed with the Slack and
  requirements servers.
- Every core version pin flows through one place per workspace, so adopting a core release is a
  single mechanical step: `systemprompt-api` moved into `tests/Cargo.toml`'s
  `[workspace.dependencies]`, and `scripts/sync-release-version.sh` rewrites the
  `systemprompt-evaluation` and `systemprompt-api` pins in the test workspace too.
- The 0.48.0-specific release notes in `docs/install/docker.md` are marked
  `<!-- pinned-release -->` so the blanket version sweep leaves them as statements about that
  release.
- Contexts default to the last 30 days with an explicit All time option, paginate 50 users with
  three conversation previews each, and share filtered metrics and totals. Users, groups, projects
  and sessions reduce repeated lookups through batch aggregation; expensive dashboard read
  transactions disable PostgreSQL JIT without dynamic SQL. User detail pages use consistent
  form-section cards; admin data providers consolidate conversation request reporting.
- Bridge installation and download guidance follow the pinned core reference and supported
  connection flow; the obsolete macOS repair walkthrough is removed.

### Fixed

- `.sp-table__cell--stacked` set `display: flex` on the `<td>` itself, taking the cell out of the
  table box model so the painted cell and its zebra stripe stopped short of the column on the
  sessions page. The rule is scoped so the `td` keeps `display: table-cell`.
- The user tab's conversation table keeps to the listing width.
- The admin header's help icon and install button do something again.
- `just start` no longer lets a Docker hiccup preempt its takeover prompt.
- The test tiers build again against core 0.50 and ship the offline SQLx cache it needs.

### Removed

- The Slack integration and the `admin_console` agent that existed only to serve it.
- The knowledge-bank and requirements-workflow MCP servers, with their crates, configs, admin
  routes, jobs and tests. The Google Drive knowledge sync and the three-skill requirements
  workflow described in earlier notes are gone with them. The seven `[workspace.dependencies]`
  entries that existed only for the knowledge bank (`calamine`, `quick-xml`, `regex`, `futures`,
  `htmd`, `pdf-extract`, `zip`) are pruned.
- The Playwright suite is out of the repository and kept as a local dev flow.

### Operator notes

- **Profile keys.** `services.sources[]`, `services.cache_dir` and `services.on_fetch_failure`
  are new and unused this release; `gateway.quota_fault_mode` is new and defaults to `open`, so a
  profile that omits it behaves as before.
- **Bundle pinning, when you do it.** `ghcr_pull_token` (`<github-user>:<read:packages PAT>`)
  must exist in the production `secrets.json` before the first boot with a `services.sources`
  entry. `on_fetch_failure: use_bundled` boots without the Europe workspace on a failed fetch and
  reports it at `GET /api/v1/admin/services/status`; switch to `use_last_good` once a fetch has
  succeeded. Move the pin with `just services-pin <digest>` then `just deploy`, or
  `POST /api/v1/admin/services/refresh?restart=true`; rollback is the same with the previous digest.
- **Core migrations.** 017 adds `access_control_rules.source`. 018 adds a `BEFORE UPDATE`
  trigger that refuses every `UPDATE` on `governance_decisions` (a recorded decision is evidence;
  `DELETE` stays available for retention and erasure). 022 adds `ai_requests.upstream_latency_ms`,
  NULL for rows written before the migration.

## 0.47.0 — 2026-09-06

### Breaking



- **The web extension's migration chain is retired: a clean database bootstraps from the
  declarative schema and boot seeds alone.** All 22 `extensions/web/schema/migrations/*.sql`
  files are deleted. Core ≥0.32 stamps migrations as applied on fresh installs instead of
  executing them, so migration files only ever ran on established databases — and every known
  deployment (including the production Fly tenant, verified at head) had applied them; orphaned
  `extension_migrations` rows are inert. `departments` moves from `12_management.sql` to
  `16_organizations.sql` with its final shape (`org_id NOT NULL`, `departments_org_fk`,
  `idx_departments_org_name` — the names the old backfill migration created, so fresh and
  established databases converge). Boot seeds grow to three insert-if-absent files
  (`admin_oauth_client`, `marketplace_plans`, `house_organization`); the seed-contract test
  enforces both the manifest and `ON CONFLICT … DO NOTHING`. Demo tenants, users, and traffic
  leave the boot path entirely: they are seeded only by the demo flow
  (`demo/02-seed-demo-tenants.sh` + `demo/fixtures/demo-tenants.sql`), and
  `services/access-control/plans.yaml` no longer recreates the demo organizations on every
  boot. This removes the seed-data-in-migrations pattern whose checksum-drift/repair-replay
  failure mode caused the 2026-08-19 production boot loop.

### Added



- **A value-architecture diagram now accompanies the deployment topology.**
  `/documentation/deploy-target-architecture` gains a "Where the value sits" section showing
  the control plane full size above a compressed data-plane strip of the resources the platform
  team provisions, plus the four capabilities (WAF, IAM, Vault, monitoring) whose infrastructure
  equivalents cannot see agent semantics. `scripts/make-value-architecture.py` generates both
  `docs/architecture/value-architecture.drawio` — editable in app.diagrams.net — and the published
  `storage/files/images/architecture/value-architecture.svg` from one model, so the two cannot
  drift; edit the script, not the outputs.

- **Proposed target deployment architecture is now published documentation.**
  `/documentation/deploy-target-architecture` carries the platform team's OCI end-state
  diagram (`storage/files/images/architecture/oci-target-architecture.png`), states where the
  boundary between the platform team's infrastructure and this software falls, and buckets
  every component as already built, deliberate non-goal, or one of four named gaps — Vault-backed
  secrets, an object-storage backend, node-local generated content, and per-node scoping of
  spawned MCP processes. It is labelled proposed throughout and defers to
  `/documentation/deploy-oracle-cloud`, which remains the only architecture that runs. The
  reasoning, and the criterion for moving a line from the proposed page to the one that
  runs, were recorded in a decision record kept with the local engineering notes.

- The knowledge bank is now the full project-context RAG engine (Phase 0 of the AI Kit
  migration; the component specifications are kept with the local engineering notes, and
  the requirement ids they define are pinned by `tests/fixtures/project-context/`), served
  as a **remote MCP server** at
  `https://astound.systemprompt.io/api/v1/mcp/knowledge-bank` over **one shared index**.
  Users connect from Claude Code / Cowork with their own Atlassian e-mail and API token as
  `x-atlassian-email` / `x-atlassian-api-token` headers (optional `x-atlassian-base-url`);
  `sync_knowledge` — now open to every signed-in user — reads Confluence (v2 API, footer
  comments) and Jira (JQL search, comments) **as that caller** inside the
  `systemprompt-mcp-knowledge-bank` process and grants every document it writes to
  `user:<caller>`. A page several people can read is chunked and embedded once (content
  hash + embedding cache) and granted to each of them; on a complete fetch the caller's
  grants on pages that disappeared upstream are removed and documents left with no grants
  are deleted. Sync state is per `(source_type, user_id)`, so `list_knowledge_sources`
  reports the caller's own counts and last sync. Hits carry `date`, `date_source`, `lines`
  and chunk position so the agent policy in the `project_context` skill can rank by
  authority and recency.

- Admin-only `prune_knowledge {stale_days?, dry_run?}` drops the grants of users with no
  sync in `stale_days` (default 90) or whose account is gone, deletes orphaned documents,
  and prunes the date and embedding caches; `knowledge_index_stats` (now admin-only) adds
  syncing users, grants, cache rows and database size. The same numbers and the same prune
  SQL are reachable from psql with `just knowledge-db-{report,prune}`.

- The index gets its own Postgres on Fly: `deploy/fly/knowledge-db/` and
  `just knowledge-db-{create,provision,psql}` provision `sp-a2f658d8bc5f-knowledge` with
  pgvector (the shared `systemprompt-db-prod` cluster has no `vector` extension), and the
  `knowledge_database_url` secret points the child at it; where the secret is absent the
  instance database is used. Procedure: `docs/install/knowledge-db.md`.

- `services/skills/project_context` and the `project-context` plugin ship the agent-side
  contract (scope every query, archive opt-in, authority > recency) to every signed-in
  user through the `enterprise-demo` marketplace.



- The bundled `systemprompt` MCP server stamps `tools/list` and
  `resources/templates/list` through core's `build_tool_list_result` and
  `build_resource_template_list_result`, so both carry the SEP-2549 cache metadata
  (`ttlMs`, `cacheScope`) that protocol `2026-07-28` requires. A client that parks
  connectors on a missing stamp now sees this server as conformant.



- **Slack is now an inbound surface, restricted to admins.** `/systemprompt <cli command>` in
  Slack runs against this instance and answers in the channel. `services/slack/astound.yaml`
  declares the app (signing secret and bot token by reference, the bot shared with the existing
  outbound alerting in `slack_alerts.rs`) and routes the slash-command key — not a channel id,
  because core dispatches on every `message` in a routed channel, not only `app_mention`. Four
  gates stand between a Slack message and a CLI call, each denying by default: the workspace
  rule projected from `authz.allowed_roles`, the sender's identity, the scope of the token core
  mints for them, and the MCP server's own audience/scope/role requirements. A non-admin gets an
  ephemeral `⛔`, audited like any other refusal.

- **`services/agents/admin_console.yaml` — the first A2A agent this instance ships.** The
  inbound messaging pipeline can only dispatch to an agent; this one carries the `systemprompt`
  MCP server and nothing else, runs on port 9101, and declares `oauth.scopes: [admin]` so a
  token minted for a non-admin sender is refused at the A2A door. It is bound into the
  `astound-admin` plugin and declares its own admin-only rule in `roles.yaml`, which opts it out
  of the marketplace's `[user]` cascade.

- **`POST|DELETE /api/public/admin/users/{user_id}/slack-identity`** — link or detach the Slack
  account a user drives the platform from, for accounts whose Slack profile carries an
  unconfirmed or different email and so cannot take the automatic path. Body:
  `{"slack_user_id": "U…"}`. Writes the same `federated_identities` row the Salesforce Connect
  flow uses, under `https://slack.com`, and refuses to steal a mapping owned by another user.

### Changed



- **This repository now builds against published systemprompt core 0.47.0.** Both
  `[patch.crates-io]` blocks (`Cargo.toml`, `tests/Cargo.toml`) are commented out again,
  every core pin reads `0.47.0`, `bridge/CORE_REF` names the `v0.47.0` tag, and all three
  lockfiles resolve the core crates from crates.io. Core 0.47.0 counts reasoning tokens,
  excludes cached prompt tokens from `input_tokens`, retries transient upstream 429/503,
  unions every enabled marketplace into the bridge manifest, and refuses to boot a gateway
  route to a token-billed model with no declared cache-read rate — every priced model in
  `services/ai/providers.yaml` already declares one.

- **The gates run on one toolchain.** `clippy.toml` `msrv` now matches the manifest's 1.96,
  `preflight-static` format-checks `tests/` and `bridge/` as well as the root (the `tests/`
  workspace had never been gated and is formatted here), and the E2E job starts the stack
  detached so it reaches its health wait instead of spending its timeout on `just start`.
  Five repository functions the admin redesign no longer calls, but the internal fork still
  does, carry the dead-code gate's `lint-ok: unused-pub` annotation.



- **This repository now builds against published systemprompt core 0.46.0.** Both
  `[patch.crates-io]` blocks (root `Cargo.toml` and `tests/Cargo.toml`) are commented out, every
  pin moved to `0.46.0` via `scripts/sync-release-version.sh`, and `bridge/CORE_REF` is `v0.46.0`
  so the bridge is proven against the same core the server crates come from. Three consequences
  reach this repo directly. Governance gained `mode: enforce | warn` and a `Decision::Warn`
  verdict carrying the same `DenyReason` an enforcing policy would — the webhook handler in
  `extensions/web/admin/src/handlers/webhook/governance/` treats it as an allow and annotates the
  response, so a policy can be measured before it is enforced. User listings now exclude anonymous
  visitors by default: `create_anonymous` stores every visitor as an ordinary `users` row, so the
  admin directory had been spending a page of 50 on traffic rather than accounts; the opt-in is
  explicit (`list_including_anonymous` and siblings) and `--role anonymous` is unaffected. And the
  high-entropy secret backstop no longer denies filesystem paths — a macOS `$TMPDIR` scored as one
  high-entropy token, which denied **every** Claude Code request on an affected Mac.

- The knowledge-bank schema moved from `extensions/web/schema/19_knowledge_bank.sql`
  (never registered) to `extensions/mcp/knowledge-bank/schema/knowledge_bank.sql`, applied
  by the binary itself. **pgvector and `bedrock_api_key` are now hard requirements**: the
  child exits non-zero without them (`knowledge-bank: database <host> has no pgvector; it
  is required`) and core fails the platform boot — the inert `StubRetriever` mode is gone,
  so a deployment can no longer boot with a knowledge bank that silently cannot search.
  `services/mcp/knowledge-bank.yaml` stays `enabled: true` and the server grant in
  `services/access-control/roles.yaml` is every signed-in user; only `user:<id>` grants
  are written now, one per user who synced the document, and the retrieval-time grant join
  decides what each caller sees. `knowledge_sync_state` is replaced by
  `knowledge_user_sync_state` (keyed by source and user) and `knowledge_document_grants`
  gains `granted_at`. The decision records for the shared remote index and for running
  ingestion in process are kept with the local engineering notes.

- Model access sits behind a `ModelProvider` trait (`model.provider` in the config);
  Bedrock is the only implementation. A failing full-text arm or reranker now degrades a
  search instead of failing it.

- `services/knowledge-bank/config.yaml` changed shape: `bedrock:` moved under `model:`,
  `atlassian.base_url` is required, `knowledge_database.secret` names the index database
  secret, `ingestion` keeps only `doc_concurrency`, and every source declares `kind`
  (`confluence` | `jira`), kind-specific scope and `strategy` — nothing about who may read it.
  The `project_context` skill gained a "Connect" section with the `.mcp.json` headers.



- Adopted systemprompt core 0.38.0 from crates.io (typed marketplace keep-sets,
  the `keep_sets` authz resolver with bulk entity loading, `SubjectRef`/`DeviceId`
  identifiers, fallible `ContextId` construction, and the
  `ai_gateway_policies.priority` / `users.name`-uniqueness migrations). The
  marketplace filter's hand-rolled shrinking (`marketplace_filter/keepsets.rs`)
  is deleted in favour of core's `MarketplaceCandidate::retain_entries`, and
  polymorphic entity/subject references across the admin repositories and
  handlers now use typed ids (`EntityRef`, `SubjectRef`, `DeviceId`,
  `MarketplaceId`, `UserId`) instead of raw strings; JSON/template output is
  unchanged.

- Plan and ACL YAML loaders now validate the whole document before writing:
  a grant naming an entity with no catalog row is an error instead of minting a
  phantom catalog entry. Two kinds of inert grant left `plans.yaml`: the
  `astound-admin` marketplace grants (the admin control plane is not a
  marketplace — access rides the `roles.yaml` admin gating), and the pilot
  plan's `claude-opus-tier` gateway-route deny, whose route id no profile or
  roles pass ever registered.

- Governance SSR repositories are gated behind a new `governance-ssr` cargo
  feature (default off in this fork, which does not ship the upstream
  `ssr_governance` surface); the shared repository files stay identical across
  the fork family while their dead-in-this-fork queries compile out.

- The bridge is rebuilt against systemprompt-core 0.38.0 (the sibling
  `../systemprompt-core` checkout at the v0.38.0 release commit,
  `3730961ea4cd`) and restaged into `storage/files/downloads/`, tagged
  `bridge-v0.18.0`.

- Tracked systemprompt-core 0.36.0, then 0.37.0, on the way to the 0.38.0
  adoption above. The 0.36.0 hop was pin-only: the breaking
  `McpDomainError::PortHolderUnverifiable` variant is not matched in this repo, and
  the messaging and Slack APIs 0.36.0 changed are not used here.



- **A Slack app's `authz.allowed_roles` is now enforced, not just documented.** Core wrote the
  projection (`ingest_slack_apps`) but nothing ever called it, so the field described an
  intention no rule backed. `repositories/config/acl_yaml_loader.rs` now runs it at startup
  beside the `roles.yaml` pass, writing a `slack_workspace:<workspace_id>` entity with
  `default_included=false` and an allow rule per listed role. The Slack app file therefore stays
  the single place that says who may drive a workspace — `roles.yaml` deliberately carries no
  `slack_workspace` rules, only a pointer.

- **The `astound-dev` plugin (v2.0.0) now ships the full Astound development suite** — 68 skills,
  mirroring the team's [sfcc-next-cursor](https://github.com/Astound-Digital/sfcc-next-cursor)
  Cursor tooling repo. 62 skills are ported 1:1 into `services/skills/` (snake_case ids:
  `b2c-hooks` → `b2c_hooks`), spanning B2C build (`b2c_*`, incl. the 435-file offline `dw.*`
  corpus in `sfcc_api_classes`), Storefront Next (`sfnext_*`), operations (`atlassian`,
  `b2c_config`, `b2c_logs`, …), release (`git_commit`, `b2c_code`, `b2c_mrt`, …), and test
  (`playwright_cli`, `code_review`, `a11y_audit`, `systematic_debugging`). Because this instance
  ships skills rather than agents, the Cursor repo's 22 non-OpenSpec rules are folded into the
  new `dev_rules` skill and its 12 relevant agents/commands are folded into the skills they
  orchestrated (code-review + security-auditor → `code_review`, git-manager → `git_commit`,
  diagnosis/fix/fix-verification → `systematic_debugging`, perf-optimizer →
  `sfnext_performance`, scapi-cartridge-dev → `b2c_scapi_custom`, planning/feature-conductor/
  implement → the `dev_plan`/`dev_build` entry skills). The OpenSpec/opsx, project-context, and
  eval machinery was deliberately not ported. The four existing `dev_*` skills remain as
  entry-point routers with their `## Astound rules` drop-in sections now filled.

- **Four admin user-management skills in the `astound-admin` plugin**, all driving the
  admin-only `systemprompt` MCP CLI passthrough: `manage_users` (create/update/delete/merge/
  bulk/export), `block_users` (account suspension + IP bans — note `admin users ban` is keyed to
  an IP address, not a user), `manage_roles` (promote/demote/assign, with the
  sign-out-and-back-in token-reissue caveat), and `manage_sessions` (list/force-end/cleanup).
  Destructive commands document the confirm-then-`--yes` guardrail the CLI enforces. Each skill
  carries an admin-only entity rule in `services/access-control/roles.yaml`.



- **Adopted systemprompt-core 0.32.1 (published).** Patch bump via
  `scripts/sync-release-version.sh 0.32.1` (workspace version, `tests/` pins, image tags);
  lockfiles re-resolve the published crates. Carries core's `admin bootstrap` owner-email fix
  (explicit `system_admin.email`; already-bootstrapped installs unaffected) and the bridge
  browser-launch stdio fix, so both bridge binaries were rebuilt and redeployed.

- **Adopted systemprompt-core 0.32.0 (published).** All `systemprompt`/`systemprompt-security`/
  `systemprompt-extension` pins move from 0.31.0 to 0.32.0, both `[patch.crates-io]` blocks are
  re-commented (marker: `# INACTIVE: core 0.32.0 is published`) so the build resolves the
  published crates, lockfiles re-resolve against crates.io, and the `.sqlx` offline caches were
  regenerated (936 queries). Adoption fallout across the extensions tracks core's 0.32 API:
  the CLI session store's `load`/`load_or_reset` split, the Salesforce CLI's staged bootstrap
  errors (`stage_err`), and assorted admin/jobs error-adaptation sites now annotated under the
  tightened `check-http-errors` gate.

- **Adopted systemprompt-core 0.31.0 (published).** All `systemprompt`/`systemprompt-security`/
  `systemprompt-extension` pins move from 0.30.1 to 0.31.0 via
  `scripts/sync-release-version.sh 0.31.0` (workspace version, `tests/` pins, Helm chart 0.9.0
  with appVersion 0.31.0, and the CasaOS/DigitalOcean image tags), with both `[patch.crates-io]`
  blocks left commented so the build resolves the published crates. No adoption fallout: the
  extensions already compile against the 0.31 API surface and the `.sqlx` offline caches
  validate unchanged.

- **Adopted systemprompt-core 0.30.1 (published).** All `systemprompt`/`systemprompt-security`/
  `systemprompt-extension` pins move from 0.29.0 to 0.30.1 via
  `scripts/sync-release-version.sh 0.30.1` (workspace version, `tests/` pins, Helm chart 0.8.0
  with appVersion 0.30.1, and the CasaOS/DigitalOcean image tags), with both `[patch.crates-io]`
  blocks left commented so the build resolves the published crates, not the 0.31-in-progress
  sibling. Adoption fallout handled per `docs/RELEASING.md` Step A0: the `settings:` block in
  `services/config/config.yaml` moves to core's snake_case keys (`agent_port_range`,
  `mcp_port_range`, `auto_start_enabled`, `schema_validation_mode` — the camelCase forms now
  fail boot validation), migrations ran with the new binary, and the `.sqlx` offline caches were
  regenerated (932 queries).

- Three shared files re-synced with the template sibling to satisfy the fork-drift gate: the
  `systemprompt` MCP server's text fallback pairs the artifact with a `Ran `<command>``
  summary so structured clients don't see stdout twice, SSR render failures convert through the
  new `From<AdminTemplateError> for AdminError` instead of a formatted internal error, and a
  duplicated comment token in the governance authn handler is gone. Integration tests updated to
  core 0.30.1's wire shape, where a tool result's text block carries `summary\n\nbody`.

- `admin_user_report` is now strictly read-only: its role-mutation commands moved to
  `manage_roles`/`manage_users`, and its `session list` invocation was corrected to the CLI's
  positional form (`admin users session list <user-id>`).

- The `enterprise-demo` marketplace catalogue includes all 67 new skills; the marketplace
  version is unchanged, so the checked-in marketplace JSON needed no regeneration (the
  validation gate pins plugin list + marketplace version only).

- Both MCP server extensions (`systemprompt`, `knowledge-bank`) track core's current MCP API:
  output schemas come from `McpOutputSchema::validated_schema()` instead of
  `ToolResponse::schema()`, and tool dispatch threads the new `ClientProfile` through a
  `Dispatch` context struct. Integration tests updated to match.

- Contact email migrated from `ed@tyingshoelaces.com` to `ed@systemprompt.io` everywhere it was
  published: workspace `authors` (root + bridge), plugin author blocks, the web theme
  `support_email`, `AGENTS.md`, docs, examples, and the recorded demo SVGs.

- `scripts/build-coordinator.sh` fingerprints the `bridge/` tree, so bridge edits correctly
  invalidate coordinated build results.

### Fixed



- **The MCP CLI location and the ingestion job's settings were read from
  process-global state**, so tests that varied them were only correct one per
  process. The CLI's binary and working directory now come from a `CliLocation`
  resolved at the composition root, replacing the `SYSTEMPROMPT_CLI_PATH` and
  `SYSTEMPROMPT_WORKDIR` reads; the ingestion job takes `delete_orphans` as a job
  parameter and resolves its blog config from the job context's own `AppPaths`
  rather than the process-wide `BlogConfigValidated::cached()`. None of those
  environment variables was sanctioned, and nothing outside the tests set them.
  The subject-dimension registry here was already keyed per database.

- The inline-comment gate walked only top-level `tests/**/*.rs`, so every nested
  `extensions/**/tests/*.rs` passed vacuously. Widening the glob surfaced 22 real
  `///` uses in test code, now converted, and two clippy failures that had been
  invisible to the gate.

### Removed



- The knowledge bank's host-owned ingestion surface: `kind: files` sources and the PDF/DOCX
  parsers, the `storage/knowledge/` tree and the compose `app_knowledge` volume, the
  `ingestion.schedule` cron, the `systemprompt-mcp-knowledge-bank ingest` subcommand, the
  grant translator (`GrantResolver`, `atlassian.group_map`, `unmapped_groups`, per-source
  `grants:`), Confluence restriction reads and the Jira security-level fail-closed rule
  (Atlassian enforces both for the syncing user), and the `atlassian_base_url` /
  `atlassian_email` / `atlassian_api_token` service-account secrets. Users read Atlassian
  with their own credentials and are granted what they synced; there is no service account.



- **The repo is slimmed to what this instance actually deploys.** The Helm chart (`helm/`),
  the DigitalOcean/CasaOS deploy scenarios (`deploy/` now keeps only `clean-client/` and
  `salesforce/`), the `demo/` recording, scenario, architecture, and governance suites
  (`demo/` now keeps the preflight, seed, and fixtures used by live flows), and the
  `docs/install/` tree are deleted. The preflight source-gate suite grows to 23 gates and
  `preflight-full` adds a cargo-hack pass; `scripts/check-file-size.sh` and friends tolerate
  the removed directories.

- ~~`coverage/baseline.json`: the tracked coverage ratchet baseline is retired.~~ Reverted in
  the same release: `coverage-check` (part of `just preflight`) hard-fails without a baseline,
  so retiring the file silently disabled the ratchet. The baseline is re-recorded at the current
  coverage instead — total 82.51% (up from 81.17), global floor restored at 80.0.

- Stale `Unreleased` bullets describing the systemprompt-core 0.22→0.23 pin bump — that upgrade
  shipped long ago and is superseded by the released `0.26.0` entry below.

## bridge-0.17.1 — 2026-07-23

### Fixed

- The Windows bridge GUI now actually renders styled. The webview served itself from `http://sp.app`; the `.app` TLD is HSTS-preloaded in Chromium, so WebView2 force-upgraded every stylesheet/script request to `https://sp.app`, bypassing wry's `http://sp.*` interception filter — the document rendered but every subresource died on the real network. Core now serves the Windows GUI over `https://sp.app` with wry's `with_https_scheme`, so the HSTS upgrade is a no-op and assets are intercepted normally.

## bridge-0.17.0 — 2026-07-23

### Fixed

- The Windows bridge splash no longer renders as raw unstyled HTML. Core's generated GUI asset manifest keyed entries with host filesystem paths, so a native Windows build produced backslash keys (`css\main.css`) that never matched the webview's forward-slash URL lookups — every stylesheet and script 404'd silently. Core now normalizes manifest keys to URL form, fails the build on a backslash key or a missing `css/main.css`, and logs asset 404s instead of serving them silently.
- The Windows bridge no longer opens to a blank window. Core's GUI asset router missed the new session service module; core now generates its routing table from the staged web tree, and this repo's overlay opts out of core's Windows resource embed (`SYSTEMPROMPT_BRIDGE_WINRES=off`) so the branded icon is the only one linked.
- The bridge setup overlay is rebased onto core's current GUI: it gains the one-way setup latch and settled-snapshot guard (removes the splash flicker during startup probing), the preserved logo slot required by core's DOM reconciler, locale fallbacks in the gateway probe strings, and the splash-to-app fade.

## 0.14.8 — 2026-07-03

### Removed

- The vestigial pre-generated `storage/files/plugins/` tree and the `just marketplace` recipe (`core plugins generate`) that produced it. The bridge plugin-file endpoint assembles every bundle live from the `build_plugin_bundle` pipeline — the same bytes the gateway hashes into the signed manifest — so the static tree was never served and only invited drift from the manifest hash.
## 0.26.0 — 2026-07-28

### Changed

- Tracks systemprompt-core 0.26.0. The governance webhook supplies the `call_id` that `PolicyContext` now requires: the webhook is this call's only enforcement point and nothing upstream hands it an identity, so it mints one per request. A policy that accumulates state can use it to tell a repeat evaluation of one call from a second call.
- The deployment manifests (Helm, CasaOS, DigitalOcean) pin the 0.26.0 image; the Helm chart is 0.7.0 with appVersion 0.26.0. `render.yaml` tracks `latest` by design and is unchanged.

## 0.14.7 — 2026-06-03

### Fixed

- The `systemprompt` MCP server no longer self-deadlocks on reentrant CLI calls. The tool handler shelled out via the blocking `std::process::Command::output()` from inside its async `handle`, parking a Tokio worker for the lifetime of the child. When the child command was itself one that connects back to the same server (for example `plugins mcp tools --server systemprompt` calling `list_tools`), the parent held a worker waiting on the child while the child waited on the parent's server to answer, so the reentrant call only unblocked when the client's 30s timeout fired and returned an empty tool list. `cli::execute` is now `async` and uses `tokio::process::Command::output().await`, so the parent future yields while the child runs and the reentrant request is serviced normally.

## 0.12.0 — 2026-05-27

### Breaking

- **Aligned with core's split `access_control_entities` + `access_control_rules` schema.** Every direct sqlx call against `access_control_rules` either drops `default_included` from its column list or JOINs `access_control_entities` for it. Template-side `repositories::access_control` (`set_entity_rules`, `bulk_set_rules`) now upserts the catalog row before inserting grants — required by the FK migration 007 added on core. `AccessControlRule` and `AccessControlRuleInput` lose the `default_included` field; dashboard payloads carry it via the entity-level endpoints instead.
- **`gateway_acl::get_default_included` / `set_default_included` replaced** by `gateway_acl::get_entity` (returns `Option<EntityRow>`) and `gateway_acl::upsert_entity(pool, route_id, default_included, source)`. The webhook handler, marketplace filter, gateway catalog, `entity_access`, and `effective` modules transit through the new API; an absent catalog row resolves to `default_included: None`, which the core resolver maps to `DenyReason::UnknownEntity`.
- **Publish pipeline gains an `access_entity_bootstrap` stage** before `acl_yaml_load`. The stage upserts one `access_control_entities` row per `gateway.routes[]` declared in the active profile (`source = "profile:<path>"`). Without this stage the new FK on `access_control_rules` would reject every grant ingested from `services/access-control/`. MCP / agent / skill / plugin / marketplace bootstrapping comes with task #3.
- **Tool-use governance now runs on core's shared `Decision` / `GovernancePolicy` plane.** Every built-in policy (`secret_scan`, `scope_check`, `tool_blocklist`, `rate_limit`) implements `systemprompt_security::policy::GovernancePolicy` and returns the typed `systemprompt_security::authz::Decision` (`Allow { matched_by }` / `Deny { reason: DenyReason::… }`). Audit rows in `governance_decisions.evaluated_rules` are now produced from the typed `DecisionAudit { decision, principal, target, chain }` blob — the previous `serde_json::json!([{rule, result, detail}])` shape is gone. Downstream dashboards or alert rules that decoded the old `evaluated_rules` shape must be updated to the new schema; the top-level columns (`decision`, `policy`, `reason`) are unchanged.
- **`webhook::governance::types::GovernanceContext`, `RuleEvaluation`, `EvaluatedRule`, and `AuditRecord` were removed**, along with `webhook::governance::rules` (replaced by an inlined chain walk inside `webhook::governance::handler`). `Policy` / `PolicyContext` / `PolicyOutcome` no longer exist in `webhook::governance::policy`; the module re-exports `GovernancePolicy` from core. Extensions that registered third-party policies via `inventory::submit!` must switch to the core trait and return `Decision`/`DenyReason` typed values.

## 0.11.2 — 2026-05-25

Aligned with `systemprompt-core` 0.11.2: the gateway model allow-list moves from `services/ai/gateway-policies.yaml` into the profile catalog (`.systemprompt/profiles/<name>/catalog.yaml`).

### Breaking

- **`services/ai/gateway-policies.yaml` no longer carries `allowed_models:`.** Core's `GatewayPolicySpec` has dropped the field; the spec uses `deny_unknown_fields`, so a stale `allowed_models:` will fail boot. Exposed-model declarations move to the profile catalog instead.
- **`endpoint:` and `api_key_secret:` removed from every `gateway.routes[*]` entry.** Both fields now live exclusively on `GatewayProvider` in the catalog; the route references its provider by id and resolves endpoint + secret through the catalog. Core 0.11.2's `deny_unknown_fields` rejects route YAML that still carries them. Operators upgrading from 0.11.1 whose admin UI wrote those fields must strip them before boot — one-shot fix: `yq -i 'del(.gateway.routes[].endpoint) | del(.gateway.routes[].api_key_secret)' .systemprompt/profiles/<name>/config.yaml`. Endpoint + secret are managed at the provider level going forward.
- **`GatewayRouteView` admin DTO drops `endpoint` + `api_key_secret`.** Admin API clients posting `POST /api/admin/gateway/routes` no longer need to send (or can send) these two fields; serde drops them silently on input, and the persisted YAML omits them on output. The companion `validate_route` check loses the inline-secret-prefix detector along with the field it guarded.
- **Two-pass authz on `/v1/messages` (model + route).** The `extensions/web/admin/src/handlers/webhook/governance/authz.rs` webhook now sees both `EntityRef::GatewayModel(ModelId)` and `EntityRef::GatewayRoute(RouteId)` per request — the handler is entity-kind agnostic so no code change, but operators should expect roughly 2× rows in `governance_decisions` per inference call and may want to add model-scoped rules to `access_control_rules` to start exercising the new gate.

### Added

- **Profile gateway catalog (`gateway.catalog_path`)** points at a sibling `catalog.yaml` declaring providers + models (with optional aliases). The dispatcher's `is_model_exposed` gate consults the catalog before route resolution, so a wildcard route (`claude-*`) cannot leak a model the catalog has not declared. Adding a model means editing one file.
- **`just setup-local`** generates the catalog alongside the profile so fresh clones have a consistent baseline.

### Changed

- **`services/ai/gateway-policies.yaml` renamed to `services/gateway/policies.yaml`.** Tracks core's loader path move. The one-release fallback that briefly lived in core was removed before 0.11.2 ships — deployments still on the legacy path MUST move the file before upgrading (see core's 0.11.2 breaking notes).
- **`demo/scenarios/airgap/{02-load.sh,03-governance.sh,architecture.md}`** updated to reflect the new gate ordering, the new policy path, and that policies carry quotas/safety only.
- **`services/content/documentation/gateway-api.md`** points operators at the catalog as the model-exposure surface.
- **`justfile airgap-test` comment** updated to point at the new policy path.

## 0.11.0 — 2026-05-21

Aligned with `systemprompt-core` 0.11. Workspace version bumped from 0.9.2 → 0.11.0.

### Changed

- **Governance policy renamed `secret_injection` → `secret_scan`.** Clean break, no backward compatibility. The policy value emitted into `governance_decisions.policy` is now `secret_scan` (`extensions/web/admin/src/handlers/webhook/governance/policies/secret_scan.rs`). All read paths — repositories (`governance_grp/{portfolio.rs,risk_score.rs}`), the `14_audit_event_notify.sql` trigger, the homepage narratives in `extensions/web/site/src/homepage/demo_scanner/`, and every demo script — were updated to the new name in the same release. The dead `POLICY_SECRET_INJECTION` constant in `extensions/web/admin/src/types/constants.rs` was removed. **Any external dashboard, alert rule, or analytics query pinned to the literal `secret_injection` must be updated to `secret_scan`; historical rows still carrying the old policy string will no longer match any query and will not trigger the `audit_event_notify` breach severity.**

### Added

- **`016_swap_marketplace_admin_owner_to_admin.sql`** seeds the bootstrap `admin` user (`status='active'`, `roles=['admin','user']`) and re-owns the `marketplace-admin` OAuth client to it. Core's `oauth_clients.owner_user_id` NOT NULL constraint (core migration `004_oauth_client_owner`) wiped the synthetic owner introduced in `015_reseed_oauth_client_owner`; this migration replaces it with the real admin row that the scheduler resolves at startup.
- **`017_align_admin_email_with_cli.sql`** aligns the seeded admin's email with what core's CLI local-trial resolver expects (`admin@localhost.dev`). Without this, `admin agents message` would `find_by_email` miss and then collide on the `users.name='admin'` unique key when trying to auto-provision.
- **`015_reseed_oauth_client_owner.sql`** (band-aid kept for upgrade ordering) creates a synthetic `system` user owning `marketplace-admin` so fresh clones get past `010_seed_oauth` once core enforces NOT NULL `owner_user_id`. Superseded by 016 on the next migrate; the row is cleaned up there.

### Fixed

- **`docker/entrypoint.sh`** now runs `systemprompt admin bootstrap` between `infra db migrate` and `infra services start --foreground`. The scheduler refuses to start unless an active admin user resolves; the entrypoint previously assumed a human had run the bootstrap manually.
- **`justfile setup-local`** mirrors the same call after `just migrate`. Fresh clones on a developer machine now get an `admin` user without manual intervention.
- **`demo/00-preflight.sh` Step 0** now pre-checks `.systemprompt/credentials.json` expiry. Expired or absent creds produce a single actionable line and set `CLOUD_OFFLINE=1` for downstream demos; local-profile demos continue normally. Replaces the old behaviour where the cloud-token-expired WARN line was repeated on every CLI invocation throughout the suite.
- **`demo/00-preflight.sh` Step 3** now fails loud when the `/admin/profile` plugin-token scrape returns nothing. The previous silent fallback ("falling back to admin token") wrote the admin-scope JWT to `demo/.token`, so every `scope=service` demo silently degraded to `scope=admin` and analytics filtered on `session_id=plugin_cowork-bundle` returned empty. The fallback was tech debt masking the absence of a plugin-token mint command — see core issue D-4 for the missing `admin keys issue-plugin-token`. Demos that need plugin scope will not run until that command lands.
- `plugins mcp list`, `plugins mcp logs`, `plugins mcp validate`, and `admin agents registry` all work end-to-end against the template clone — the earlier AppPaths-not-initialized, missing-log-file, missing-`--service`, and registry JSON parse errors are gone with core 0.11.
- **`demo/users/01-user-crud.sh`** renamed to `01-user-listing.sh` to match its actual operations (list/count/stats/search only — no C/U/D). Mutating user demos remain isolated per the existing convention (see `04-ip-ban.sh`).

### Security

- Every scheduled job now requires an explicit `owner:` field in `services/scheduler/config.yaml`. The owner is a real admin username — there is no special "system" user. Existing installs must add `owner:` to each job entry; startup fails loudly until they do. The configured owner becomes `JobContext.actor` for every `execute()` call and the principal recorded in audit rows. See `services/content/documentation/authentication.md` for the full attribution model.
- Removed the synthesized `"admin"` fallback in the plugin-env handler. Requests without an authenticated cookie session and without an explicit `user_id` query parameter now return `401 Unauthorized` instead of impersonating the first admin user.
- Replaced the hardcoded `'system'` literal in the secret-migration audit log with the configured job owner. Every row in `secret_audit_log` now traces to a real `users` row.
- Added a `just lint-no-synthesis` guard (wired into `just clippy`) that fails the build if `UserId::new("…")` appears with a string literal in non-allowlisted extension code. Prevents future synthesis from sneaking in.

### Fixed

- `services/plugins/enterprise-demo/config.yaml`: dropped the dead `scripts:` block that referenced two missing files (`demo/01-seed-data.sh`, `demo/sweep.sh`). `core plugins validate` now reports zero errors for this plugin.
- `extension_migrations` tracking-table drift on the `web` extension reconciled (was 15 rows applied vs 11 declared). Migration-status summary now shows clean `11/11`. Clones with the same drift can either run `just repair-migrations` or `DELETE FROM extension_migrations WHERE extension_id = 'web' AND version IN (1, 4, 8, 13)` — the four legacy migrations consolidated out of the source tree.
