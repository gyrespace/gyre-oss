//! Applies pending GyreDB migrations to the database `DATABASE_URL` names.
//!
//! Services migrate on startup; this binary is for when no service should
//! run, such as before refreshing the SQLx query cache (`just prepare_db`).

use anyhow::Context;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let database_url = std::env::var("DATABASE_URL").context("DATABASE_URL must be set")?;

    let pool = gyre_db_client::connect(&database_url, 1)
        .await
        .context("failed to connect to the database")?;

    gyre_db_client::migrate(&pool)
        .await
        .context("failed to migrate the database")?;

    pool.close().await;
    println!("migrations applied");
    Ok(())
}
