---
title: "Authentication"
description: "The one way into the platform: Dynapps single sign-on (Microsoft Entra ID over OpenID Connect, with Entra groups deciding roles). Covers the SSO provider model, reason codes, the sign-in audit table, operator recovery from the CLI, sessions, JWTs, and route protection."
author: "Dynapps"
slug: "authentication"
keywords: "authentication, login, sso, entra id, oidc, openid connect, sso_login_events, session, JWT, security, provisioning"
kind: "guide"
public: true
tags: ["authentication", "security", "login"]
published_at: "2026-03-02"
updated_at: "2026-11-24"
after_reading_this:
  - "Sign in as a Dynapps user with Dynapps SSO"
  - "Understand how Entra ID groups become platform roles and entitlements"
  - "Recover operator access from the CLI when SSO is unavailable"
  - "Understand how session cookies and JWTs govern authenticated access"
  - "Know which admin routes are public and which require a session"
related_playbooks:
  - title: "Set Up Dynapps SSO (Microsoft Entra ID)"
    url: "/documentation/entra-id-sso-setup"
  - title: "User & Access Management"
    url: "/documentation/enterprise-user-access"
  - title: "Create & Manage Users"
    url: "/documentation/admin-user-management"
  - title: "Secrets Management"
    url: "/documentation/secrets-management"
  - title: "Install the Desktop Bridge"
    url: "/documentation/bridge-install"
---

# Authentication

**TL;DR:** There is exactly one way into the platform in a browser, and it
stores no password. Everyone signs in with **Dynapps SSO** (Microsoft Entra
ID, over OpenID Connect) and their **Entra groups** decide what
they can do. There is no second login form, no self-registration, and no
in-browser invite redemption; operator recovery happens from the **CLI**.

The directory is the authority. A `Dynapps-Systemprompt-*` group in Entra ID
is the entitlement; the platform reads it at every sign-in and never stores a
credential of its own for SSO users. The desktop bridge is not an exception:
linking a device sends you through the same browser sign-in, and the link code
it returns is only minted for a session SSO already created.

Being the authority means the directory can also take things away. A sign-in
refused because the Entra group is gone does not merely fail — it revokes the
sessions and bridge credentials that sign-in's owner already holds. See
[Deprovisioning](#deprovisioning).

## Path 1 — Dynapps Users: Dynapps SSO

This is how everyone who is not a platform operator signs in.

### The provider model

Sign-in is run by core's **SSO driver** (`SsoDriver`). A *provider* only
speaks its protocol: it builds the redirect to the identity provider and
validates what comes back. Everything around that — state correlation, replay,
the identity policy, provisioning, the session and the audit row — belongs to
the driver, so every provider gets the same guarantees and the same failure
codes.

One SSO provider is registered in this installation, against Microsoft Entra
ID; an optional email and password sign-in is described in
[Path 2](#path-2--password-sign-in-optional-off-by-default). A provider whose config is disabled or incomplete is simply not
registered.

| Provider id | Protocol | Config | Start | Callback |
|---|---|---|---|---|
| `entra-oidc` | OpenID Connect, code flow with PKCE (query return) | `services/web/config/entra-oidc.yaml` | `/admin/auth/entra/start` | `GET /admin/auth/entra/callback` |

Core also mounts every registered provider generically at
`/api/v1/core/sso/{id}/start`, `/api/v1/core/sso/{id}/callback` (query or
form-POST). The `/admin/auth/entra/*` paths above are aliases onto the same
driver, kept because they are the URLs the Entra ID App Registration was
registered with. The
difference is only in failure handling: the aliases always send a refused or
unconfigured sign-in to `/admin/login?sso=<reason>`.

The login page shows **Sign in with Microsoft** when `entra-oidc` is
registered; a `?redirect=` on the login page is carried through the start.

### What happens on a sign-in

**Start.** The driver asks the provider for its redirect, then stores the
attempt server-side in `sso_state_bindings`: the provider, the post-login
destination, the OIDC nonce and PKCE
verifier, and a hash of a fresh **binder** value. The raw state and binder
are never stored — both are keyed by HMAC-SHA-256 with the at-rest pepper. The
row lives **600 seconds** and is **single-use**. The binder goes to the
browser as the `sp_sso_bind` cookie (`HttpOnly`, `Path=` the provider's
callback, `Max-Age=600`, `Secure` unless the API is served over plain
`http`), `SameSite=Lax`. The post-login destination must be a
same-origin relative path; anything else falls back to `/admin`.

**Callback.** The driver, for every provider:

1. Correlates the return: the `state` must
   match an unconsumed, unexpired row for this provider, and the `sp_sso_bind`
   cookie must match the row's binder. A return with no state is refused:
   OIDC never accepts unsolicited sign-ins.
2. Lets the provider validate the response: an
   RS256 `id_token` from the tenant's JWKS, issuer, audience, `tid`, expiry
   and nonce.
3. Requires a subject, then claims the assertion id in the **replay guard**
   (`sso_replay_guard`, scoped per provider) until the assertion expires —
   one hour if the provider gives no expiry. A second sight of the same
   assertion is refused.
4. Requires an email and lowercases it.
5. Applies the provider's identity policy (`SsoIdentityPolicy`): email domain, then group overage, then the group
   requirement, then group → role mapping. See
   [Groups as entitlements](#groups-as-entitlements).
6. Resolves the local user by `(issuer, subject)`; if there is no link and
   the policy sets `link_by_email` (the shipped config does), links a verified,
   allow-listed email to the active, interactive local account that already
   owns it, so an operator created with `admin users create` signs in without
   a duplicate account. Otherwise, if `auto_provision` is on, provisions one.
   An inactive or non-interactive (service) account is refused.
7. **Writes the resolved roles onto the account** (see below), mints a
   session, and sets it as the `access_token` cookie.
8. Records the outcome in `sso_login_events` and runs the installation's
   sign-in sink: the `login` activity and the directory group and project memberships
   (`services/web/config/groups.yaml`), replacing the directory-sourced rows
   from the last sign-in (`source = 'adfs'`, a historical label for directory
   membership) and leaving dashboard-granted
   ones alone. An Entra group that maps to nothing leaves the person in the
   derived `unassigned` group.

**Roles are overwritten on every SSO sign-in to an account SSO
provisioned.** An account that existed before it was linked to its Entra
identity keeps its roles; SSO does not change them. For a provisioned account,
this installation's role resolver hands core's driver the policy's roles — the mapped roles, or
`default_roles` (`[user]`) when no group maps — joined with the roles an admin
granted by hand in the dashboard (`user_manual_roles`), and the driver writes
that set to `users.roles` before minting the session. A role granted only by
`systemprompt admin users role promote|assign` is written to `users.roles`
alone, not to `user_manual_roles`, and is therefore **replaced at that
person's next SSO sign-in** (it survives only if the policy resolves no roles
at all, i.e. `default_roles: []` and no group maps). A sign-in that removes
every admin-minting role revokes the account's older sessions and tokens
before the new session is minted. Grant a role
that must survive SSO from `/admin/roles` or the user's detail page, or map it
from an Entra group.

**Admin is a permission, not just a role.** The session token's permissions
come from `permissions_for_roles`: only the `admin` role mints the `admin`
permission (alongside `user`); every other role, `platform_admin` included,
mints `user` alone. Map `platform_admin` together with `admin`, as the shipped
configs do (`[platform_admin, admin, user]`).

### Reason codes

Every refused sign-in lands on `/admin/login?sso=<reason>`. The code is
deliberately coarse; the finer reason is on the audit row.

| `?sso=` | Audit `reason` | Cause | Message shown on the login page |
|---|---|---|---|
| `unavailable` | `unavailable` | Provider not registered (disabled, incomplete config, OIDC client secret missing) or its OIDC discovery document is unreachable | Single sign-on is not configured on this instance yet. |
| `correlation_lost` | `state_lost` | State missing, expired (600 s), already used, or the `sp_sso_bind` cookie does not match | Sent a sign-in this platform did not start. Start again. |
| `correlation_lost` | `unsolicited` | A return with no state, for a provider that does not accept unsolicited sign-ins | (same) |
| `invalid_assertion` | `invalid_assertion` | Signature, audience, destination, issuer, tenant, nonce or validity failed — or the user cancelled at Entra ID | Refused or cancelled the sign-in, or returned a response that could not be verified. |
| `invalid_assertion` | `replayed` | The assertion id was already used | (same) |
| `no_subject` | `no_subject` | No subject (OIDC `sub`) | Did not identify your account. |
| `no_email` | `no_email` | No email claim and no address in `preferred_username` | Did not return an email address. |
| `forbidden` | `forbidden` | Email domain not in `allowed_email_domains` | Your account is not on an email domain this platform accepts. |
| `group_overage` | `group_overage` | Entra ID sent an overage pointer instead of the group list | Your account is in too many Entra ID groups. |
| `no_group` | `no_group` | No group at all and `deny_without_group: true` | Your account is not in a Systemprompt-* Entra ID group. |
| `not_provisioned` | `not_provisioned` | No linked account and `auto_provision` off | No account exists for you yet. |
| `email_in_use` | `email_in_use` | An existing account owns the verified email and the issuer's link policy does not allow email linking | An existing account already uses your email address. |
| `link_ineligible` | `link_ineligible` | The account that owns the verified email cannot be linked (for example a service account) | Your email address belongs to an account that cannot be linked. |
| `account_unavailable` | `account_unavailable` | The linked account is inactive, disabled or deleted | Your account is disabled or no longer available. |
| `error` | `error` | Anything else — the server log has the detail | Sign-in failed or the sign-in page expired. |

The messages live in `storage/files/js/pages/admin-login.js`; an unknown code
shows the `error` message.

### The sign-in audit table

Every attempt — success or refusal — is one row in `sso_login_events`:
`occurred_at`, `provider_id`, `issuer`, `outcome` (`success` or `refused`), `reason` (refusals only, the
audit reason above), `user_id` (successes only), `email`, `external_sub`, `ip`
and `groups_count`. A refused sign-in is as visible as an accepted one.

```sql
-- Refusals in the last day, by provider and reason
SELECT provider_id, reason, count(*)
FROM sso_login_events
WHERE outcome = 'refused' AND occurred_at > now() - interval '1 day'
GROUP BY 1, 2 ORDER BY 3 DESC;

-- One person's recent attempts
SELECT occurred_at, provider_id, outcome, reason, ip, groups_count
FROM sso_login_events
WHERE email = 'jane@dynapps.es'
ORDER BY occurred_at DESC LIMIT 20;
```

Run them with `systemprompt infra db query "<sql>"` (see
`systemprompt infra db --help`).

### Groups as entitlements

Two things read the Entra groups:

- **Roles** — `group_roles` in the provider's config (`entra-oidc.yaml`) maps an Entra group object id (from the
  `groups` claim) to `platform_admin`,
  `admin`, `project_manager`, `developer`, `knowledge_worker` and/or `user`
  (`group_role_patterns` adds glob matches such as
  `Dynapps-Systemprompt-PM-*`). The directory half of the role set is
  re-projected on every sign-in. What each role opens is on
  [Create & Manage Users → Roles](/documentation/admin-user-management#roles).
- **Membership** — `services/web/config/groups.yaml` maps a group onto a
  platform *group* (who someone is, and what workspace they reach) and a
  *project* (what work their usage is attributed to). Both are database rows
  an admin can also edit from the dashboard.

Groups and projects are the two narrowest shared bands of the access-control
precedence ladder: person 0 → project 140 → group 150 → linked account 170 →
role 200. The narrowest band that names a person decides, and an entity with
rules is closed to everyone they do not name. Every grant — marketplaces
included — is declared in `services/access-control/rules.yaml`; see
[Access Control](/documentation/access-control).

A directory change is observed at the **next sign-in**, and until then an
existing session keeps what it was given, bounded by the session TTL
(`security.jwt_access_token_expiration`; 30 days on the production profile).
The exceptions are the ones that revoke: losing the group that grants `admin`
and a refused sign-in both tear down the person's credentials, and disabling
the account from the console is enforced on every JWT-bearing request within
about 30 seconds. The full table is in
[Lifecycle](/documentation/entra-id-sso-setup#lifecycle-joiners-movers-and-leavers).
There is no SCIM endpoint and no single logout, so nothing observes a
change between sign-ins.

Linking a desktop bridge is not a second login: the device-link approval runs
inside a browser session (SSO, or a password sign-in where it is on) and mints a *device* credential from it.

The same approval can also open the person's UI session for a desktop app
(DynWork), so one "Allow" gives the app both its device key and the person's
documents session. The app asks for it by adding a `person_ui` client's PKCE
request to the link (`client_id`, `redirect_uri`, `scope`, `code_challenge`,
`code_challenge_method=S256`). `/bridge-auth/device-link` checks it the way
core checks a UI session request — a declared `person_ui` client, a redirect
registered for it, an S256 challenge, scopes the client declares — and refuses
the link with a page that says why if any of it is wrong, or if only some of
the five fields came; it never falls back to a plain device code. Only a
browser sign-in can approve one, never a bearer token, and only one less than
a day old: an older sign-in is first sent through Entra ID with `max_age`, then
back to the same page. The UI session starts from that sign-in time, not from
the click. Core's `POST /v1/auth/bridge/session-pat` then returns a `ui_code`
next to the device key. A link may also name the device key it `replaces`,
by its `key_prefix` (`sp-live-` and 12 hex characters, the part of the PAT
before the dot; not secret, and all a device knows of its key): approval
revokes it when it is an unrevoked `device` key of the same person and ignores
any other prefix.

## Path 2 — Password sign-in (optional, off by default)

An instance can also sign people in with an **email and a password**. It is one more sign-in method, not a replacement for SSO, and it exists only where an operator turns it on with `services/web/config/password-login.yaml`:

```yaml
enabled: true            # without the file, or false, nothing below exists
lockout:
  max_failures: 5        # wrong passwords before the account locks
  lock_minutes: 15
allowed_roles: []        # roles every password account gets besides `user`; never admin or a manage role
default_group: demo      # group every password account joins
default_expiry_days: 30  # prefilled expiry; empty = never expires
```

- **Who creates accounts.** Nobody signs up. A `platform_admin` creates, resets and disables them at `/admin/password-accounts` (an `admin` without `platform_admin` gets 403; a user without the console is sent to their profile). The generated password is shown once, in the response to that action, and is never stored, logged or put in a URL: the table `password_credentials` keeps only its argon2id hash.
- **Signing in.** `/admin/login` shows the form; `POST /admin/auth/password/login` mints the same browser session as an SSO sign-in, with `auth_time` the moment of the sign-in, so permissions, groups, the device link and DynWork behave the same. A wrong password, an unknown email and a locked account give the same answer (`?password=invalid`); `expired` and `disabled` are told only to the right password.
- **Lockout and expiry.** `lockout.max_failures` wrong passwords lock the account for `lockout.lock_minutes`. Unknown keys make the file invalid, and an invalid file keeps the sign-in off (logged). The hourly job `password_login_expiry` deactivates accounts past their expiry and revokes their sessions and credentials; disabling does it at once.
- **One email, one sign-in method.** An email that already has an account (from SSO or not) cannot get a password, and core refuses an SSO sign-in with the email of a password account (`email_in_use`). Because core would let an SSO provider with `link_by_email: true` claim such an account, password sign-in **stays off**, with the reason in the log, while any SSO provider has `link_by_email: true`. The shipped `entra-oidc.yaml` has it on, so an instance that wants both must set it to `false`.
- **When it is off.** The route and the admin page are not mounted: a signed-in caller gets 404 and an anonymous one is sent to the login page like any other protected path, and the login page is unchanged. Production instances that only use Entra do not ship the file.
- **DynWork.** The device link needs a browser sign-in from the last 24 hours. For a password account an older one sends the person to `/admin/login?redirect=…&reauth=1`, also where Entra is enabled, and after the password sign-in they return to the same link; anyone else goes through Entra when it is enabled, and to the login page when it is not. Set `security.ui_session.step_up_max_age_secs` equal to `absolute_secs` on such an instance, or Drive actions that need a recent sign-in will ask for the link again.

## Operator Recovery — CLI Only

SSO is the only browser door. That makes the directory a dependency: if
Entra ID is unreachable, nobody signs in through the web UI. Recovery is
therefore deliberately out-of-band and does not run through the login page at
all.

Operators are created out-of-band and there is no way to self-provision one.
The self-registration endpoint and the public invite-redemption page have both
been removed — not disabled behind a flag, removed — so no browser request can
create an account. Accounts are provisioned by operators or by SSO when a signed assertion passes the configured domain and group-claim gates and `auto_provision` is enabled.

```bash
# Create the account and grant the admin role
systemprompt admin users create --name "Jane" --email jane@dynapps.es
systemprompt admin users role promote jane@dynapps.es admin --yes
```

For access when SSO itself is down, mint a CLI admin session directly against
the database rather than through the web UI. This, `systemprompt admin bridge
issue-code`, and a personal access token minted from an existing admin session
are the platform's **break-glass** credentials: they are retained deliberately
so an Entra ID outage is not a lock-out, they are operator tools rather than a
second user-facing login, and every one of them needs either database access or
an SSO session that already exists.

```bash
systemprompt admin session switch production   # or the profile you are recovering
systemprompt admin session login
```

The WebAuthn credential tables and the CLI's
`admin users webauthn generate-setup-token` command still exist for
out-of-band credential enrolment, but **no page in this installation presents a
passkey challenge** — nothing in the browser consumes one. Treat passkeys as
dormant infrastructure, not as a live sign-in path.

Roles are **not** carried in the session token. They are read from the user
record on every request through a 30-second cache, so promoting or demoting an
operator takes effect within half a minute — no sign-out, no waiting for a
token to refresh. The OAuth
*scope* minted into the JWT is fixed at issue time, so a change that widens the
scope itself still needs a fresh sign-in.

An operator who also signs in through SSO does **not** keep a role granted only
from the CLI: each SSO sign-in replaces the account's roles with what the
directory maps (or `user`) joined with only the roles granted by hand in the
dashboard. Grant a break-glass operator's `admin` on `/admin/roles` (or map it
from an Entra group) if that operator also signs in through SSO. See
[The provider model](#what-happens-on-a-sign-in).

## Configuring SSO

The provider has one config file, which embeds the identity policy
(`allowed_email_domains`, `group_roles`, `group_role_patterns`,
`default_roles`, `deny_without_group`, `auto_provision`):

- `services/web/config/entra-oidc.yaml` — **OIDC** (`entra-oidc`): tenant id,
  client id, `redirect_path`, scopes, the groups claim. The client secret is
  not in the file: it is read from the secrets store under
  `entra_oidc_client_secret` (see
  [Secrets Management](/documentation/secrets-management)).

**[Set Up Dynapps SSO (Microsoft Entra ID)](/documentation/entra-id-sso-setup)** is the full
procedure: what your Entra ID administrator registers, the claims, every
config key, how groups become roles and per-entity entitlements, and
certificate rotation.


## Deprovisioning

Removing someone from their `Dynapps-Systemprompt-*` group is the whole deprovision
step. There is nothing else to click.

Blocking the next sign-in would not be enough on its own: a cookie session and a
linked bridge both outlive the assertion that created them, so a directory
change that only guarded the front door would leave a working desktop app behind
it. So when a sign-in is refused for a missing group, a group overage or an
off-list domain (`no_group`, `group_overage`, `forbidden`), and
when a returning sign-in's groups no longer map to `admin`, the platform revokes
that user's:

- browser sessions (`user_sessions`),
- bridge PATs (`user_api_keys`) — the desktop app must be linked again,
- enrolled device certificates,
- any unredeemed bridge device-link code.

Rows are marked revoked, never deleted: what someone held and when it was taken
away is part of the audit trail.

One caveat worth knowing when you are timing a removal: a gateway token already
minted stays valid for its hour. Revocation stops the *next* one, so treat "the
bridge is dead" as true within the hour, not within the second. For an immediate
cut, close the account.

## Session Management

| Property | Value |
|----------|-------|
| **Cookie name** | `access_token` |
| **Token format** | JWT |
| **Expiry** | `security.jwt_access_token_expiration` in the profile, also the cookie's `Max-Age`; there is no default — the profile must set it. Production: 2,592,000 seconds (30 days) |
| **Cookie flags** | `path=/`, `HttpOnly`, `SameSite=Lax`, `Secure` on HTTPS |
| **Required scopes** | `user` or `admin` |

That expiry is the outer bound on a session, not the only thing that ends
one. Every request also confirms the session row is still active and the user
record is still active (the latter through a 30-second cache), so revocation
and account disablement cut a session short well before the token expires. A
bridge token minted from a PAT is separate and lives one hour.

Every admin request passes through two middleware layers. **User context
middleware** extracts and validates the JWT, then loads the user's roles and
project into a `UserContext`. **Auth check middleware** rejects protected
routes without a valid user ID, returning HTTP 401.

`UserContext` carries `user_id`, `username`, `email`, `roles`, `group_ids`,
`project_ids`, the caller's marketplace `participation`, and the derived flags
`is_admin`, `is_console`, `is_platform_admin` and `is_developer`.

To sign out, clear the `access_token` cookie.

## Public vs. Protected Routes

| Route | Access |
|-------|--------|
| `/admin/login` | Public |
| `/admin/auth/entra/*` | Public — the SSO start and callback |
| `/api/v1/core/sso/{id}/*` | Public — core's generic routes onto the same providers |
| `/admin/profile`, `/admin/history`, `/admin/connect`, `/admin/connectors` | Any valid session, including a plain `user` |
| `/admin/analysis/conversations`, `/admin/analysis/versions`, `/admin/sync` and the session, request, trace and context detail pages | A valid session with `admin` / `platform_admin`, **or** marketplace participation — scoped to the participant's marketplaces |
| `/admin/*` (everything else) | A valid session **and** a console role (`admin` or `platform_admin`) |
| Admin JSON writes (`/api/public/admin/*` mutations) | `admin` or `platform_admin` |
| Adding or removing AD-group mappings on groups and projects (`POST`/`DELETE /api/public/admin/{groups,projects}/{id}/ad-mappings`) | `platform_admin` only |
| `/bridge-auth/*` | Requires a valid session — the desktop link runs through SSO |

`/admin/login` and the SSO routes above are the *entire* public surface. There is
no public registration, credential-enrolment, or invite-redemption route; if you
are adding one, you are adding a second way in.

Anonymous requests to a protected route are redirected to
`/admin/login?redirect=…`. A signed-in user **without** a console role is not
shown a 403 for console pages — they are redirected to `/admin/profile`, unless
the page is one their marketplace participation opens. JSON admin API routes
return HTTP 403 instead. The role model, including participation, is on
[Create & Manage Users → Roles](/documentation/admin-user-management#roles).

## System-originated actions

Every action recorded by the platform — including scheduled jobs, hooks, and MCP-server invocations — traces to a real `users` row. There is no separate "system user" or synthesized principal. The platform refuses to attribute work to an invented identity.

### How ownership is declared

Each scheduled job in `services/scheduler/config.yaml` carries an explicit `owner:` field naming an existing admin user:

```yaml
- name: publish_pipeline
  extension: web
  owner: admin
  schedule: "0 */15 * * * *"
  enabled: true
```

At startup the scheduler resolves `owner:` to a `users.id`. If the named user does not exist or is inactive, startup fails loudly — the platform refuses to run with unowned jobs. To change ownership, edit the YAML and restart.

### How attribution flows

The resolved owner becomes `JobContext.actor` for every `execute()` call. Job implementations consume it through `ctx.actor()` and pass it to any audit-row write. Governance audit rows carry three fields that together give full forensic clarity:

| Column | Meaning |
|--------|---------|
| `user_id` | The accountable principal — a real `users.id`. |
| `actor_kind` | The surface that ran the action: `user`, `job`, `mcp`. |
| `actor_id` | A label for that surface (job name, MCP server name, etc.). |

A direct human action shows as `(user_id = alice, actor_kind = 'user', actor_id = 'alice')`. A scheduled job owned by Alice shows as `(user_id = alice, actor_kind = 'job', actor_id = 'publish_pipeline')`. Same accountability column, different surface, queryable separately:

```sql
SELECT actor_kind, user_id, COUNT(*)
FROM governance_decisions
GROUP BY actor_kind, user_id;
```

### Why no separate "system" user

A dedicated "system" identity would be either a synthesized principal (impersonation) or a backdoor account with no real human accountability. Neither passes the "every action traces to a real user" bar. The designated owner is a normal admin who legitimately authorized the platform's existence by installing it — same accountability model as a unix crontab. Compromising the designated owner is exactly as bad as compromising that admin's credentials directly; there is no additional power and no amplification path.

## Service accounts and machine credentials

A workflow or farm run that writes to a provider with a machine credential acts as a **service account**, never as a shared global key. A service account is a `users` row with `account_kind = 'service'`. Core refuses every interactive login for it: session login, passkey, bridge code and OAuth authorization code. Each workflow definition names the account it runs as.

Administrators manage them at **People & access → Service accounts** (`/admin/identity/service-accounts`):

1. **Create** the account with a name and an email. It starts with the plain `user` role.
2. **Attach a machine credential** per provider, keyed by the MCP server id:

| Kind | Non-secret identifiers | Secret | What the broker returns |
|------|------------------------|--------|-------------------------|
| `github_app` | App ID, installation ID, optional API URL | App private key (PEM) | A short-lived installation token core mints from the App key. |

The secret is sealed with the platform master key in an envelope bound to the account and provider. It is never rendered or returned, and attaching again rotates it. Only a service account may hold a machine credential, and an account that still holds one cannot be deleted.

When core's MCP client asks the credential broker (`/api/public/connectors/{provider}/token`) for a service account's bearer, the broker requires the `x-systemprompt-caller` purpose core forwards from the run. It issues a token only for `workflow:<definition_id>:write` or `farm:<id>`. Any other purpose, or none, is refused with 403 and logged under the `connector_broker` target with the account, provider and caller. The broker does not mint anything itself. It opens the sealed secret and hands it to core's machine grant (`connector_grant::MachineGrant`), the same code that serves core-managed connectors declared with `grant: app_installation` or `client_credentials`, so there is one token exchange and one token cache. Core caches a minted token until two minutes before it expires; the cache key includes the credential's rotation time, so a rotated credential never serves the previous token. People keep the per-user OAuth path unchanged.

`services/access-control/rules.yaml` grants the Dynapps portal servers to the `service-accounts` group that every new service account joins; a service account reaches those through the portal OAuth grant an admin connects on its page, not a machine credential. Odoo itself is reached only through the hosted `dynapps-odoo` server, as the caller's own portal account.
