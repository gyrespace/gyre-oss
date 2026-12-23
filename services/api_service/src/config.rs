//! Service configuration, read once from the environment at startup.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr},
};

use anyhow::Context;

#[cfg(test)]
mod test;

/// Address the service binds when `HOST` is unset: loopback, so a service run
/// on a workstation is not reachable from the network. Containers set
/// `HOST=0.0.0.0`.
const DEFAULT_HOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Port the service listens on when `PORT` is unset.
const DEFAULT_PORT: u16 = 8080;

/// Connection pool size when `DATABASE_MAX_CONNECTIONS` is unset.
const DEFAULT_DATABASE_MAX_CONNECTIONS: u32 = 10;

/// The path Google redirects the browser back to, appended to `PUBLIC_URL`.
/// The full URL must be registered as a redirect URI on the OAuth client.
const GOOGLE_REDIRECT_PATH: &str = "/oauth/callback";

/// A configuration value that must never reach logs or error messages.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// The secret itself. Call this only where the value is used.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<redacted>")
    }
}

/// Everything the service reads from its environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// `DATABASE_URL`: the GyreDB connection URL. Required.
    pub database_url: String,
    /// `HOST`: the address to listen for HTTP requests on.
    pub host: IpAddr,
    /// `PORT`: the port to listen for HTTP requests on.
    pub port: u16,
    /// `DATABASE_MAX_CONNECTIONS`: the connection pool's upper bound.
    pub database_max_connections: u32,
    /// `PUBLIC_URL`: the origin people open the app at, such as
    /// `https://gyre.example.com`, without a trailing slash. Required.
    pub public_url: String,
    /// `GOOGLE_CLIENT_ID`: the Google OAuth client's id. Required.
    pub google_client_id: String,
    /// `GOOGLE_CLIENT_SECRET`: the Google OAuth client's secret. Required.
    pub google_client_secret: Secret,
    /// `EMAIL_ENCRYPTION_KEY`: the AES-256 key stored email content is
    /// encrypted with: 32 random bytes, base64-encoded. Required.
    pub email_encryption_key: Secret,
    /// `EMAIL_ENCRYPTION_KEY_PREVIOUS`: the key that was current before the
    /// last rotation, so mail stored under it stays readable until it is
    /// re-imported. Optional.
    pub email_encryption_key_previous: Option<Secret>,
}

impl Config {
    /// Where Google sends the browser after sign-in.
    pub fn google_redirect_url(&self) -> String {
        format!("{}{GOOGLE_REDIRECT_PATH}", self.public_url)
    }

    /// Load the configuration from the process environment.
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Load the configuration through `lookup`, which returns a variable's
    /// value or `None` when it is unset.
    fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        // A variable set to an empty string counts as unset.
        let read = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());

        let database_url = read("DATABASE_URL").context("DATABASE_URL must be set")?;

        // Everywhere, a developer's machine included: the database holds
        // people's mail, and nothing reaches it over an unverified channel.
        gyre_db_client::require_verified_tls(&database_url)
            .context("the database connection must use verified TLS")?;

        let host = match read("HOST") {
            Some(value) => value.parse().context("HOST must be an IP address")?,
            None => DEFAULT_HOST,
        };

        let port = match read("PORT") {
            Some(value) => value.parse().context("PORT must be a port number")?,
            None => DEFAULT_PORT,
        };

        let database_max_connections = match read("DATABASE_MAX_CONNECTIONS") {
            Some(value) => value
                .parse()
                .context("DATABASE_MAX_CONNECTIONS must be a positive integer")?,
            None => DEFAULT_DATABASE_MAX_CONNECTIONS,
        };

        let public_url = read("PUBLIC_URL")
            .context("PUBLIC_URL must be set")?
            .trim()
            .trim_end_matches('/')
            .to_owned();

        // Sign-in cookies are `Secure`, which browsers honour over plain HTTP
        // only on localhost. Anywhere else the app must be served over HTTPS.
        if !is_loopback_http(&public_url) {
            anyhow::ensure!(
                public_url.starts_with("https://"),
                "PUBLIC_URL must start with https:// unless it is http://localhost"
            );
        }

        let google_client_id = read("GOOGLE_CLIENT_ID")
            .context("GOOGLE_CLIENT_ID must be set")?
            .trim()
            .to_owned();

        let google_client_secret = read("GOOGLE_CLIENT_SECRET")
            .context("GOOGLE_CLIENT_SECRET must be set")?
            .trim()
            .to_owned();

        let email_encryption_key = read("EMAIL_ENCRYPTION_KEY")
            .context("EMAIL_ENCRYPTION_KEY must be set")?
            .trim()
            .to_owned();

        let email_encryption_key_previous =
            read("EMAIL_ENCRYPTION_KEY_PREVIOUS").map(|key| Secret(key.trim().to_owned()));

        Ok(Self {
            database_url,
            host,
            port,
            database_max_connections,
            public_url,
            google_client_id,
            google_client_secret: Secret(google_client_secret),
            email_encryption_key: Secret(email_encryption_key),
            email_encryption_key_previous,
        })
    }
}

/// Whether `url` is a plain-HTTP origin on this machine, such as
/// `http://localhost:5173`: the only place a development stack without TLS
/// may run.
fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // A `user@` part could disguise the host, so it is never local.
    if authority.contains('@') {
        return false;
    }
    let host = match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}
