//! `GET` and `POST /session/privacy-curtain`: read and live-toggle the host's physical
//! monitor privacy curtain (`off` / `blank` / `poster`).
use super::{Failure, Reply, caller, json, read_body, require, require_view_or_launch};
use axum::{
    Extension,
    extract::{Request, State},
    http::StatusCode,
};
use butterpollo_config::config::PrivacyCurtainMode as HostMode;
use butterpollo_session::native::LAUNCH;
use butterpollo_stream::{privacy_curtain::CurtainSnapshot, state::Shared, tls::Connection};
use rubylight_native_api::{
    error::ErrorCode,
    privacy_curtain::{
        PrivacyCurtainMode as WireMode, PrivacyCurtainStatus, PrivacyCurtainToggleRequest,
    },
};

fn to_wire_mode(mode: HostMode) -> WireMode {
    match mode {
        HostMode::Off => WireMode::Off,
        HostMode::Blank => WireMode::Blank,
        HostMode::Poster => WireMode::Poster,
    }
}

fn to_wire_status(snap: CurtainSnapshot) -> PrivacyCurtainStatus {
    PrivacyCurtainStatus {
        mode: to_wire_mode(snap.mode),
        active: snap.active,
        emergency_dismissed: snap.emergency_dismissed,
        can_toggle: snap.can_toggle,
        monitors_covered: snap.monitors_covered,
    }
}

/// `GET /session/privacy-curtain`.
pub async fn read(State(h): State<Shared>, Extension(c): Extension<Connection>) -> Reply {
    let client = caller(&h, &c)?;
    require_view_or_launch(&client)?;
    let can_toggle = client.allows(LAUNCH);
    let snap = h.privacy_curtain.snapshot(can_toggle);
    Ok(json(StatusCode::OK, &to_wire_status(snap)))
}

/// `POST /session/privacy-curtain` with `{"mode": "off" | "blank" | "poster"}`.
pub async fn toggle(
    State(h): State<Shared>,
    Extension(c): Extension<Connection>,
    request: Request,
) -> Reply {
    let client = caller(&h, &c)?;
    require(&client, LAUNCH, "Launch applications")?;
    let bytes = read_body(request).await?;
    let req: PrivacyCurtainToggleRequest = serde_json::from_slice(&bytes).map_err(|error| {
        Failure::new(
            ErrorCode::InvalidRequest,
            format!("The body is not a privacy curtain request: {error}."),
        )
    })?;
    let mode = match req.mode {
        WireMode::Off => HostMode::Off,
        WireMode::Blank => HostMode::Blank,
        WireMode::Poster => HostMode::Poster,
        WireMode::Unknown => {
            return Err(Failure::new(
                ErrorCode::InvalidRequest,
                "mode must be off, blank, or poster.",
            )
            .into());
        }
    };
    let h_clone = h.clone();
    let snap = tokio::task::spawn_blocking(move || {
        h_clone.privacy_curtain.set_mode(mode, &h_clone.directory)
    })
    .await
    .map_err(|_| {
        Failure::new(
            ErrorCode::Internal,
            "Privacy curtain toggle task terminated unexpectedly.",
        )
    })?;
    Ok(json(StatusCode::OK, &to_wire_status(snap)))
}
