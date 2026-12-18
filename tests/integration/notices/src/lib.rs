//! `dynapps-notices` against a live Postgres, from the gate's route to the
//! inbox row: a signed delivery of the Agent Farm, taken in by the real gate
//! with the real outbox sink, and the fact it appends routed by core's real
//! notification pipeline.
//!
//! Every test runs against its OWN throwaway database with the real extension
//! schema, and self-skips when no test database is configured.

#[cfg(test)]
mod support;

#[cfg(test)]
mod inbox;
