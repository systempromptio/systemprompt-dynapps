//! `password_login_expiry` job: the hourly sweep that closes password
//! accounts past their expiry.
//!
//! The sign-in already refuses an expired password, but a session minted
//! before the expiry, a linked bridge or a personal key would outlive it. For
//! each account past its `expires_at` that is not closed yet, the sweep
//! disables the credential, deactivates the person and revokes every session
//! and credential they hold, exactly as an administrator's disable does. An
//! account removed between the list and the close is skipped. On an instance
//! without password accounts it finds nothing to do.

use chrono::Utc;
use sqlx::PgPool;
use systemprompt::database::DbPool;
use systemprompt::traits::{Job, JobContext, JobResult};
use systemprompt_web_admin_identity::repositories::password_accounts::list_expired_password_users;
use systemprompt_web_admin_identity::services::password_accounts::{
    PasswordAccountError, close_password_account,
};

use crate::error::JobError;

#[derive(Debug, Clone, Copy, Default)]
pub struct PasswordLoginExpiryJob;

/// What one sweep closed, for the log line and the job stats.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PasswordExpirySweep {
    pub accounts: u64,
    pub sessions: u64,
    pub credentials: u64,
}

impl PasswordLoginExpiryJob {
    pub async fn execute_with_pool(pool: &PgPool) -> Result<JobResult, JobError> {
        let start = std::time::Instant::now();
        let sweep = Self::sweep(pool).await?;
        let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::info!(
            accounts = sweep.accounts,
            sessions = sweep.sessions,
            credentials = sweep.credentials,
            duration_ms,
            "Password login expiry sweep complete"
        );
        Ok(JobResult::success()
            .with_stats(sweep.accounts, 0)
            .with_duration(duration_ms))
    }

    pub async fn sweep(pool: &PgPool) -> Result<PasswordExpirySweep, JobError> {
        let now = Utc::now();
        let mut sweep = PasswordExpirySweep::default();
        for user in list_expired_password_users(pool, now).await? {
            let counts = match close_password_account(pool, &user, now).await {
                Ok(counts) => counts,
                Err(PasswordAccountError::NotFound) => continue,
                Err(err) => return Err(JobError::PasswordAccount(err)),
            };
            sweep.accounts += 1;
            sweep.sessions += counts.sessions;
            sweep.credentials += counts.api_keys + counts.device_certs + counts.exchange_codes;
            tracing::warn!(
                user = %user,
                sessions = counts.sessions,
                api_keys = counts.api_keys,
                device_certs = counts.device_certs,
                "Password account expired; closed and credentials revoked"
            );
        }
        Ok(sweep)
    }
}

#[async_trait::async_trait]
impl Job for PasswordLoginExpiryJob {
    fn name(&self) -> &'static str {
        "password_login_expiry"
    }

    fn tags(&self) -> Vec<&'static str> {
        vec![crate::registry::JOB_TAG]
    }

    fn description(&self) -> &'static str {
        "Closes expired password accounts and revokes their sessions and credentials"
    }

    fn schedule(&self) -> &'static str {
        "0 10 * * * *"
    }

    async fn execute(
        &self,
        ctx: &JobContext,
    ) -> Result<JobResult, systemprompt::traits::ProviderError> {
        let db = ctx.get::<DbPool>()?;
        let pool = db.write_pool();

        Ok(Self::execute_with_pool(&pool).await?)
    }
}

systemprompt::traits::submit_job!(&PasswordLoginExpiryJob);
