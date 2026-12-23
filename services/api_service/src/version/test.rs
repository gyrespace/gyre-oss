use super::*;

#[test]
fn a_full_commit_hash_is_shortened() {
    assert_eq!(
        short_commit(Some("A1B2C3D4E5F60718293A4B5C6D7E8F9012345678")),
        Some("a1b2c3d".to_owned())
    );
}

#[test]
fn a_short_commit_hash_is_kept() {
    assert_eq!(short_commit(Some("a1b2c3d")), Some("a1b2c3d".to_owned()));
}

#[test]
fn a_build_without_a_commit_reports_none() {
    assert_eq!(short_commit(None), None);
    assert_eq!(short_commit(Some("")), None);
}

#[test]
fn anything_but_a_commit_hash_is_not_shown() {
    assert_eq!(short_commit(Some("dev")), None);
    assert_eq!(short_commit(Some("a1b2c3")), None);
    assert_eq!(short_commit(Some("<script>alert</script>")), None);
    assert_eq!(short_commit(Some("a1b2c3d\nX-Injected: yes")), None);
    assert_eq!(short_commit(Some(&"a".repeat(65))), None);
}

#[tokio::test]
async fn reports_the_workspace_version() {
    let Json(answer) = get_version().await;

    assert_eq!(answer.version, env!("CARGO_PKG_VERSION"));
}
