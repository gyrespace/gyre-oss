use super::*;

/// The variables with no default.
const REQUIRED: [(&str, &str); 5] = [
    ("DATABASE_URL", "postgres://db/gyre?sslmode=verify-full"),
    (
        "EMAIL_ENCRYPTION_KEY",
        "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=",
    ),
    ("PUBLIC_URL", "http://localhost:8090"),
    ("GOOGLE_CLIENT_ID", "client-id.apps.googleusercontent.com"),
    ("GOOGLE_CLIENT_SECRET", "client-secret"),
];

/// A lookup over the required variables with `overrides` applied on top; an
/// override with an empty value stands for an unset variable.
fn lookup(overrides: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    let mut vars: Vec<(&str, &str)> = REQUIRED
        .into_iter()
        .filter(|(key, _)| overrides.iter().all(|(overridden, _)| overridden != key))
        .collect();
    vars.extend(overrides.iter().copied());

    move |name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    }
}

#[test]
fn the_required_variables_are_enough() -> anyhow::Result<()> {
    let config = Config::from_lookup(lookup(&[]))?;

    assert_eq!(
        config,
        Config {
            database_url: "postgres://db/gyre?sslmode=verify-full".to_owned(),
            host: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: 8080,
            database_max_connections: 10,
            public_url: "http://localhost:8090".to_owned(),
            google_client_id: "client-id.apps.googleusercontent.com".to_owned(),
            google_client_secret: Secret("client-secret".to_owned()),
            email_encryption_key: Secret("QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=".to_owned()),
            email_encryption_key_previous: None,
        }
    );
    Ok(())
}

#[test]
fn each_required_variable_is_an_error_when_missing_or_blank() {
    for (name, _) in REQUIRED {
        assert!(
            Config::from_lookup(lookup(&[(name, "")])).is_err(),
            "{name} unset was accepted"
        );
        assert!(
            Config::from_lookup(lookup(&[(name, "  ")])).is_err(),
            "{name} blank was accepted"
        );
    }
}

#[test]
fn overrides_are_parsed_and_bad_values_are_errors() -> anyhow::Result<()> {
    let config = Config::from_lookup(lookup(&[
        ("HOST", "0.0.0.0"),
        ("PORT", "9000"),
        ("DATABASE_MAX_CONNECTIONS", "3"),
    ]))?;
    assert_eq!(config.host, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    assert_eq!(config.port, 9000);
    assert_eq!(config.database_max_connections, 3);

    assert!(Config::from_lookup(lookup(&[("PORT", "not-a-port")])).is_err());
    Ok(())
}

#[test]
fn the_redirect_url_is_the_public_url_plus_the_callback_path() -> anyhow::Result<()> {
    let config = Config::from_lookup(lookup(&[
        ("PUBLIC_URL", "https://gyre.example.com/"),
        ("DATABASE_URL", "postgres://db/gyre?sslmode=verify-full"),
    ]))?;

    assert_eq!(config.public_url, "https://gyre.example.com");
    assert_eq!(
        config.google_redirect_url(),
        "https://gyre.example.com/oauth/callback"
    );
    Ok(())
}

#[test]
fn the_client_secret_is_not_printed() -> anyhow::Result<()> {
    let config = Config::from_lookup(lookup(&[]))?;

    let printed = format!("{config:?}");

    assert!(!printed.contains("client-secret"));
    assert!(printed.contains("<redacted>"));
    Ok(())
}

#[test]
fn plain_http_is_accepted_only_on_loopback() {
    for url in [
        "http://localhost:5173",
        "http://LOCALHOST",
        "http://127.0.0.1:3000",
        "http://[::1]:3000",
    ] {
        assert!(
            Config::from_lookup(lookup(&[("PUBLIC_URL", url)])).is_ok(),
            "{url} was refused"
        );
    }
    for url in [
        "http://gyre.example.com",
        "http://localhost.example.com",
        "http://localhost@gyre.example.com",
        "http://10.0.0.5:3000",
        "ftp://localhost",
        "gyre.example.com",
    ] {
        assert!(
            Config::from_lookup(lookup(&[
                ("PUBLIC_URL", url),
                ("DATABASE_URL", "postgres://db/gyre?sslmode=verify-full"),
            ]))
            .is_err(),
            "{url} was accepted"
        );
    }
}

#[test]
fn the_database_connection_must_be_verified_tls_everywhere() {
    // On localhost and on a real deployment alike.
    for public_url in ["http://localhost:3000", "https://gyre.example.com"] {
        for database_url in [
            "postgres://db/gyre",
            "postgres://db/gyre?sslmode=disable",
            "postgres://db/gyre?sslmode=prefer",
            "postgres://db/gyre?sslmode=require",
        ] {
            assert!(
                Config::from_lookup(lookup(&[
                    ("PUBLIC_URL", public_url),
                    ("DATABASE_URL", database_url),
                ]))
                .is_err(),
                "{database_url} was accepted for {public_url}"
            );
        }

        for database_url in [
            "postgres://db/gyre?sslmode=verify-full",
            "postgres://db/gyre?sslmode=verify-ca&sslrootcert=/etc/gyre/db-ca.pem",
        ] {
            assert!(
                Config::from_lookup(lookup(&[
                    ("PUBLIC_URL", public_url),
                    ("DATABASE_URL", database_url),
                ]))
                .is_ok(),
                "{database_url} was refused for {public_url}"
            );
        }
    }
}

#[test]
fn a_refused_database_url_is_not_printed() {
    let Err(error) = Config::from_lookup(lookup(&[(
        "DATABASE_URL",
        "postgres://gyre:hunter2@db/gyre?sslmode=require",
    )])) else {
        panic!("accepted an unverified connection");
    };

    assert!(!format!("{error:#}").contains("hunter2"));
}

#[test]
fn the_previous_encryption_key_is_optional() -> anyhow::Result<()> {
    let without = Config::from_lookup(lookup(&[]))?;
    assert_eq!(without.email_encryption_key_previous, None);

    let with = Config::from_lookup(lookup(&[(
        "EMAIL_ENCRYPTION_KEY_PREVIOUS",
        " QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI= ",
    )]))?;
    assert_eq!(
        with.email_encryption_key_previous,
        Some(Secret(
            "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=".to_owned()
        ))
    );
    Ok(())
}

#[test]
fn encryption_keys_are_not_printed() -> anyhow::Result<()> {
    let config = Config::from_lookup(lookup(&[(
        "EMAIL_ENCRYPTION_KEY_PREVIOUS",
        "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=",
    )]))?;

    let printed = format!("{config:?}");

    assert!(!printed.contains("QUFBQUFB"));
    assert!(!printed.contains("QkJCQkJC"));
    Ok(())
}
