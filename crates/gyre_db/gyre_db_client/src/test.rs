use super::*;

#[test]
fn verifying_ssl_modes_are_accepted() {
    for mode in ["verify-full", "verify-ca"] {
        let url = format!("postgres://gyre:pw@db.example.com/gyre?sslmode={mode}");
        assert!(require_verified_tls(&url).is_ok(), "{mode} was refused");
    }
}

#[test]
fn unverified_or_missing_ssl_modes_are_refused() {
    for query in [
        "",
        "?sslmode=disable",
        "?sslmode=allow",
        "?sslmode=prefer",
        "?sslmode=require",
    ] {
        let url = format!("postgres://gyre:pw@db.example.com/gyre{query}");
        assert!(
            require_verified_tls(&url).is_err(),
            "{query:?} was accepted"
        );
    }
}

#[test]
fn the_error_does_not_contain_the_password() {
    for url in [
        "postgres://gyre:hunter2@db.example.com/gyre",
        "postgres://gyre:hunter2@db.example.com/gyre?sslmode=bogus",
    ] {
        let error = require_verified_tls(url).expect_err("accepted");
        assert!(!format!("{error:#}").contains("hunter2"));
    }
}
