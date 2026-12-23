#![deny(missing_docs)]
//! GyreDB, the application's PostgreSQL database: its schema migrations and
//! the connection pool every service shares.
//!
//! Every connection made here is encrypted with TLS and checks the server's
//! certificate; [`connect`] refuses a URL that would do less. That holds on
//! a developer's machine too: there is no unencrypted mode.
//!
//! Queries do not live here. Each domain's outbound adapter owns the SQL for
//! its own tables.

use std::{str::FromStr, time::Duration};

use sqlx::{
    PgPool,
    migrate::{MigrateError, Migrator},
    postgres::{PgConnectOptions, PgPoolOptions, PgSslMode},
};

#[cfg(test)]
mod test;

/// The schema migrations in `migrations/`, embedded at compile time.
pub static MIGRATOR: Migrator = sqlx::migrate!();

/// How long a request waits for a free connection before failing.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// Open a connection pool to GyreDB.
///
/// `database_url` must make the connection use verified TLS; see
/// [`require_verified_tls`]. Errors never contain the URL, which holds the
/// database password.
pub async fn connect(database_url: &str, max_connections: u32) -> anyhow::Result<PgPool> {
    require_verified_tls(database_url)?;

    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .connect(database_url)
        .await?;

    Ok(pool)
}

/// Check that `database_url` makes the connection use TLS and verify the
/// server's certificate: `sslmode=verify-full` or `sslmode=verify-ca`. The
/// lower modes either skip encryption or accept any certificate, so a
/// network attacker could read or impersonate the database. Point
/// `sslrootcert` at the CA that signed the server's certificate when it is
/// not a public one, as with the local development CA.
///
/// The error never contains the URL, which holds the database password.
pub fn require_verified_tls(database_url: &str) -> anyhow::Result<()> {
    let options = PgConnectOptions::from_str(database_url)
        .map_err(|_| anyhow::anyhow!("DATABASE_URL is not a valid PostgreSQL URL"))?;
    match options.get_ssl_mode() {
        PgSslMode::VerifyFull | PgSslMode::VerifyCa => Ok(()),
        _ => anyhow::bail!("DATABASE_URL must set sslmode=verify-full or sslmode=verify-ca"),
    }
}

/// Apply every migration that has not run yet.
///
/// Safe to call from several instances starting at once: SQLx holds a
/// database lock while it migrates.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    MIGRATOR.run(pool).await
}
