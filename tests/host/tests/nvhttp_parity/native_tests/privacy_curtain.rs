//! Parity tests for `GET` and `POST /api/native/v1/session/privacy-curtain`.
use super::*;
use rubylight_native_api::privacy_curtain::{PrivacyCurtainMode, PrivacyCurtainStatus};

#[tokio::test]
async fn privacy_curtain_status_matches_fixture_and_enforces_permissions() {
    let f = Fixture::new();
    let viewer = device(&f, "viewer", LIST | VIEW_BIT, false);
    let list_only = device(&f, "list-only", LIST, false);
    let launcher = device(&f, "launcher", ALL, false);

    // List-only device gets 403 permission_required on GET.
    let denied = send(
        &f,
        true,
        &list_only,
        "GET",
        &format!("{PREFIX}/session/privacy-curtain"),
        None,
        vec![],
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.json()["error"]["code"], "permission_required");

    // Viewer can read GET and gets Cache-Control: no-store and exact fixture shape.
    let reply = send(
        &f,
        true,
        &viewer,
        "GET",
        &format!("{PREFIX}/session/privacy-curtain"),
        None,
        vec![],
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.cache_control.as_deref(), Some("no-store"));
    let expected: PrivacyCurtainStatus = serde_json::from_str(include_str!(
        "../../../../client/protocol/native-api/tests/fixtures/privacy_curtain.json"
    ))
    .unwrap();
    let actual: PrivacyCurtainStatus = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(actual, expected);

    // Viewer without LAUNCH cannot POST toggle.
    let post_denied = send(
        &f,
        true,
        &viewer,
        "POST",
        &format!("{PREFIX}/session/privacy-curtain"),
        Some("application/json"),
        br#"{"mode":"blank"}"#.to_vec(),
    )
    .await;
    assert_eq!(post_denied.status, StatusCode::FORBIDDEN);

    // Launcher with unknown field gets 400 invalid_request.
    let bad = send(
        &f,
        true,
        &launcher,
        "POST",
        &format!("{PREFIX}/session/privacy-curtain"),
        Some("application/json"),
        br#"{"mode":"blank","extra":1}"#.to_vec(),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json()["error"]["code"], "invalid_request");

    // Launcher posting valid mode succeeds (idle host stays off).
    let ok = send(
        &f,
        true,
        &launcher,
        "POST",
        &format!("{PREFIX}/session/privacy-curtain"),
        Some("application/json"),
        br#"{"mode":"off"}"#.to_vec(),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);
    let status: PrivacyCurtainStatus = serde_json::from_slice(&ok.body).unwrap();
    assert_eq!(status.mode, PrivacyCurtainMode::Off);
    assert!(!status.active);
}
