#!/usr/bin/env bash
# Pre-merge gate (ported from core's lint-repo-construction.sh): repositories
# are constructed at composition roots and injected; ad-hoc
# `SomeRepository::new(&pool)` inside handler/method bodies is the
# anti-pattern this gate blocks.
#
# A `*Repository::new(` call is legal only when the file falls in one of two
# tiers:
#
#   1. Pattern-exempt (structural):
#      - **/src/repository/**            bundles and sub-repo construction
#      - extensions/web/src/router/**    the router-state composition root
#      - **/jobs/**                      per-tick scheduler job bodies
#      - extensions/mcp/*/src/server/**  MCP server composition roots
#      - extensions/cli/**               one-shot command bodies
#
#   2. The explicit file list below. Every entry carries its reason. Adding a
#      file requires justification in review — the default for new code is to
#      take the repository from the owning service's stored field, constructed
#      once where the service is built.
#
# Bundle constructors (`*Repositories::new(`) never match the regex — the
# plural suffix is the sanctioned composition form.
#
# The allowlist is checked for staleness: an entry whose file is gone or no
# longer constructs a repository fails the gate. An entry may name a file
# mid-move as `old|new`; it is satisfied by whichever of the two exists.
#
# Test workspaces are out of scope: fixtures construct repositories freely.
set -euo pipefail

cd "$(dirname "$0")/.."

ALLOWED_FILES=(
  # The inbound notices gate's router state: built once on the first router
  # call, kept in the extension and cloned into every request.
  extensions/notices/src/state.rs
  # Admin router constructs this owned managed-resource service once and injects it.
  extensions/web/shared/admin-core/src/state.rs
  # content services construct-and-store their own repository once at service
  # build; the content crate has no shared context object to inject from.
  extensions/web/content/src/services/content.rs
  extensions/web/content/src/services/ingestion.rs
  extensions/web/content/src/services/link.rs
  extensions/web/content/src/services/link_analytics.rs
  extensions/web/content/src/services/link_generation.rs
  extensions/web/content/src/services/search.rs
  # dynwork-chats builds its state once (extension.rs build_state, its composition
  # root); UserRoles constructs core's user repository there, since core hands an
  # extension a Database, not a UserService.
  extensions/dynwork-chats/src/roles.rs
  # dynbrain builds its router state once (extension.rs, its composition root),
  # and its two scheduler job bodies build the repository once per tick, as
  # **/jobs/** files do; they live with the ingest code they drive.
  extensions/dynbrain/src/extension.rs
  extensions/dynbrain/src/ingest/job.rs
  extensions/dynbrain/src/ingest/purge.rs
  # pre-gate ad-hoc handler construction; shrink by injecting the repository
  # through the router state, then delete the entry.
  extensions/web/content/src/api/handlers/links.rs
)

declare -A allowed
for entry in "${ALLOWED_FILES[@]}"; do
  IFS='|' read -r -a alternatives <<<"$entry"
  for f in "${alternatives[@]}"; do
    allowed["$f"]=1
  done
done

pattern='\b[A-Z][A-Za-z0-9_]*Repository::new('

fail=0
declare -A seen
while IFS= read -r file; do
  case "$file" in
    */src/repository/*) continue ;;
    extensions/web/src/router/*) continue ;;
    */jobs/*) continue ;;
    extensions/mcp/*/src/server/*) continue ;;
    extensions/cli/*) continue ;;
  esac
  if ! grep -q "$pattern" "$file"; then
    continue
  fi
  if [[ -n "${allowed[$file]:-}" ]]; then
    seen["$file"]=1
  else
    echo "lint-repo-construction: ad-hoc repository construction in $file"
    grep -n "$pattern" "$file" | sed 's/^/  /'
    fail=1
  fi
done < <(git ls-files -co --exclude-standard 'extensions/**/*.rs' 'src/**/*.rs' 'bridge/src/**/*.rs')

for entry in "${ALLOWED_FILES[@]}"; do
  IFS='|' read -r -a alternatives <<<"$entry"
  present=0
  constructs=0
  for f in "${alternatives[@]}"; do
    if [[ -f "$f" ]]; then present=1; fi
    if [[ -n "${seen[$f]:-}" ]]; then constructs=1; fi
  done
  if [[ "$present" -eq 0 ]]; then
    echo "lint-repo-construction: stale allowlist entry (file missing): $entry"
    fail=1
  elif [[ "$constructs" -eq 0 ]]; then
    echo "lint-repo-construction: stale allowlist entry (no repository construction): $entry"
    fail=1
  fi
done

if [[ "$fail" -ne 0 ]]; then
  echo
  echo "Repositories are constructed once at a composition root (router state,"
  echo "job body, or an owning service's stored field) and injected. See"
  echo "scripts/lint-repo-construction.sh for the exemption tiers."
  exit 1
fi

echo "lint-repo-construction: OK"
