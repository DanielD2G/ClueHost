//! Maintenance page: one card each for the host version, the virtual display driver,
//! software rendering (WARP), the gamepad driver, restarting the host and the update check.
//! `maintenance.status` is read when the page opens and every 5 s while it's on screen.

pub mod model;
pub mod releases;

use crate::motion::rise;
use crate::theme::Theme;
use crate::widgets::{
    alert, button, chip, group_rows, page_title, row, Dot, Kind, Size, INNER_RADIUS,
};
use cluehost_client::ClientHandle;
use gpui::prelude::*;
use gpui::{div, px, AnyElement, AnyWindowHandle, Context, SharedString, Task, Window};
use model::*;
use releases::ReleaseCheck;
use serde_json::json;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(5);
/// How long "Restarting…" waits for the host to come back.
const RESTART_WAIT_MAX: Duration = Duration::from_secs(30);

/// Test-only (with `CLUEHOST_PIPE` set): run "Check for updates" once the status is in.
/// For captures without input automation.
const TEST_CHECK_ENV: &str = "CLUEHOST_TEST_CHECK_UPDATES";

/// Test-only (with `CLUEHOST_PIPE` set): `1` opens the restart confirm, for the capture of a
/// confirm sheet without input automation.
const TEST_CONFIRM_ENV: &str = "CLUEHOST_TEST_CONFIRM_RESTART";

pub struct MaintenanceView {
    client: ClientHandle,
    window: AnyWindowHandle,
    connected: bool,
    selected: bool,
    status: Option<Status>,
    poll: Option<Task<()>>,
    confirm_restart: bool,
    restarting: bool,
    restart_failed: bool,
    /// Set after a successful restart request, until the host is back.
    restart_wait: Option<RestartWait>,
    restart_generation: u64,
    checking: bool,
    release: Option<ReleaseCheck>,
    test_check: bool,
}

impl MaintenanceView {
    pub fn new(client: ClientHandle, window: AnyWindowHandle) -> Self {
        MaintenanceView {
            client,
            window,
            connected: false,
            selected: false,
            status: None,
            poll: None,
            confirm_restart: std::env::var_os("CLUEHOST_PIPE").is_some()
                && std::env::var_os(TEST_CONFIRM_ENV).is_some_and(|v| v == "1"),
            restarting: false,
            restart_failed: false,
            restart_wait: None,
            restart_generation: 0,
            checking: false,
            release: None,
            test_check: std::env::var_os("CLUEHOST_PIPE").is_some()
                && std::env::var_os(TEST_CHECK_ENV).is_some_and(|v| v == "1"),
        }
    }

    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        self.selected = selected;
        if !selected {
            self.confirm_restart = false;
        }
        self.sync_poll(cx);
        cx.notify();
    }

    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        self.connected = connected;
        if !connected {
            self.confirm_restart = false;
            self.restarting = false;
        }
        if let Some(wait) = &mut self.restart_wait {
            if wait.on_connected(connected) {
                self.restart_wait = None;
            }
        }
        self.sync_poll(cx);
        cx.notify();
    }

    /// Reads the status right away and then every 5 s, while the page is selected and the
    /// host connected; reads are skipped while the window is hidden or minimized.
    fn sync_poll(&mut self, cx: &mut Context<Self>) {
        if !(self.selected && self.connected) {
            self.poll = None;
            return;
        }
        if self.poll.is_some() {
            return;
        }
        let (client, window) = (self.client.clone(), self.window);
        self.poll = Some(cx.spawn(async move |this, cx| loop {
            if crate::window_handle_shown(window, cx) {
                let result = client.call("maintenance.status", json!({})).await;
                let alive = this.update(cx, |this, cx| match result.map(|v| parse_status(&v)) {
                    Ok(Some(status)) => {
                        if this.status.as_ref() != Some(&status) {
                            if version_changed(this.status.as_ref(), &status) {
                                this.release = None;
                            }
                            this.status = Some(status);
                            cx.notify();
                        }
                        if std::mem::take(&mut this.test_check) {
                            this.check_updates(cx);
                        }
                    }
                    Ok(None) => eprintln!("maintenance.status: unexpected response"),
                    Err(e) => eprintln!("maintenance.status: {}: {}", e.code, e.message),
                });
                if alive.is_err() {
                    break;
                }
            }
            cx.background_executor().timer(POLL).await;
        }));
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        if self.restarting || !self.connected {
            return;
        }
        self.restarting = true;
        self.restart_failed = false;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call("host.restart", json!({})).await;
            this.update(cx, |this, cx| {
                this.restarting = false;
                match result {
                    Ok(_) => this.begin_restart_wait(false, cx),
                    // The host may drop the pipe before it answers: that's the restart.
                    Err(e) if e.code == "disconnected" => this.begin_restart_wait(true, cx),
                    Err(e) => {
                        eprintln!("host.restart: {}: {}", e.code, e.message);
                        this.restart_failed = true;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Shows "Restarting…" until the host reconnects, or for at most 30 s.
    fn begin_restart_wait(&mut self, dropped: bool, cx: &mut Context<Self>) {
        self.confirm_restart = false;
        self.restart_wait = RestartWait::start(dropped, self.connected);
        if self.restart_wait.is_none() {
            return;
        }
        self.restart_generation += 1;
        let generation = self.restart_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTART_WAIT_MAX).await;
            this.update(cx, |this, cx| {
                if this.restart_generation == generation && this.restart_wait.take().is_some() {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// "Check for updates": the request runs on a background thread.
    fn check_updates(&mut self, cx: &mut Context<Self>) {
        let Some(version) = self.status.as_ref().map(|s| s.version.clone()) else {
            return;
        };
        if self.checking {
            return;
        }
        self.checking = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { releases::check(&version) })
                .await;
            this.update(cx, |this, cx| {
                this.checking = false;
                this.release = Some(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    // ---------- Render ----------

    fn render_version(&self) -> AnyElement {
        let version = self
            .status
            .as_ref()
            .map(|s| s.version.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| UNKNOWN.to_owned());
        card("card-version", VERSION_TITLE)
            .child(value(version))
            .into_any_element()
    }

    fn render_vdd(&self) -> AnyElement {
        let status = self.status.as_ref().map_or("unknown", |s| s.vdd.as_str());
        let aside = if vdd_is_ready(status) {
            chip(Some(Dot::Ok), vdd_status_text(status)).into_any_element()
        } else {
            alert(vdd_status_text(status))
                .text_size(px(14.))
                .into_any_element()
        };
        card("card-vdd", VDD_TITLE).child(aside).into_any_element()
    }

    fn render_warp(&self) -> AnyElement {
        let text = self
            .status
            .as_ref()
            .map_or(WarpText::NotDetected, |s| warp_text(&s.warp));
        match text {
            WarpText::NotDetected => card("card-warp", WARP_TITLE)
                .child(value(NOT_DETECTED))
                .into_any_element(),
            WarpText::Problem(problem) => card_with_details(
                "card-warp",
                WARP_TITLE,
                vec![
                    alert(problem).text_size(px(14.)).into_any_element(),
                    detail(WARP_FIX).into_any_element(),
                ],
            )
            .into_any_element(),
        }
    }

    fn render_vigem(&self) -> AnyElement {
        let Some(status) = &self.status else {
            return card("card-vigem", VIGEM_TITLE)
                .child(value(UNKNOWN))
                .into_any_element();
        };
        match vigem_text(&status.vigem) {
            (text, Some(note)) => card_with_details(
                "card-vigem",
                VIGEM_TITLE,
                vec![detail(note).into_any_element()],
            )
            .child(alert(text).text_size(px(14.)))
            .into_any_element(),
            (text, None) => card("card-vigem", VIGEM_TITLE)
                .child(value(text))
                .into_any_element(),
        }
    }

    fn render_restart(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.connected && !self.restarting;
        if self.restart_wait.is_some() {
            return card("card-restart", RESTART_TITLE)
                .child(value(RESTARTING))
                .into_any_element();
        }
        if self.confirm_restart {
            // The confirm sheet: coral tint; only its last button is filled coral.
            return card_with_details(
                "card-restart",
                RESTART_CONFIRM,
                self.restart_failed
                    .then(|| alert(RESTART_FAILED).text_size(px(14.)).into_any_element())
                    .into_iter()
                    .collect(),
            )
            .bg(Theme::DANGER_TINT)
            // The first row of its group.
            .rounded_t(INNER_RADIUS)
            .child(button(
                "restart-cancel",
                CANCEL,
                Kind::Secondary,
                Size::Small,
                true,
                cx.listener(|this, _, _, cx| {
                    this.confirm_restart = false;
                    this.restart_failed = false;
                    cx.notify();
                }),
            ))
            .child(button(
                "restart-confirm",
                RESTART,
                Kind::Danger,
                Size::Small,
                enabled,
                cx.listener(|this, _, _, cx| this.restart(cx)),
            ))
            .into_any_element();
        }
        // Ends any stream, so never the primary button.
        card("card-restart", RESTART_TITLE)
            .child(button(
                "restart-host",
                RESTART,
                Kind::Destructive,
                Size::Small,
                enabled,
                cx.listener(|this, _, _, cx| {
                    this.confirm_restart = true;
                    this.restart_failed = false;
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    fn render_updates(&self, cx: &mut Context<Self>) -> AnyElement {
        let details: Vec<AnyElement> = match &self.release {
            None => Vec::new(),
            Some(check @ ReleaseCheck::Failed) => {
                vec![alert(check.text()).text_size(px(14.)).into_any_element()]
            }
            Some(check) => vec![detail(check.text()).into_any_element()],
        };
        let can_check = !self.checking && self.status.is_some();
        let release_url = match &self.release {
            Some(ReleaseCheck::Available { url, .. }) => Some(url.clone()),
            _ => None,
        };
        card_with_details("card-updates", UPDATES_TITLE, details)
            .when_some(release_url, |d, url| {
                d.child(button(
                    "open-release",
                    OPEN_RELEASE,
                    Kind::Primary,
                    Size::Small,
                    true,
                    move |_, _, cx| cx.open_url(&url),
                ))
            })
            .child(button(
                "check-updates",
                if self.checking {
                    CHECKING
                } else {
                    CHECK_UPDATES
                },
                Kind::Secondary,
                Size::Small,
                can_check,
                cx.listener(|this, _, _, cx| this.check_updates(cx)),
            ))
            .into_any_element()
    }
}

impl Render for MaintenanceView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // One group, one row per card; the actions come last.
        let status = group_rows([
            self.render_version(),
            self.render_vdd(),
            self.render_warp(),
            self.render_vigem(),
        ]);
        let actions = group_rows([self.render_restart(cx), self.render_updates(cx)]);
        div()
            .id("maintenance")
            .flex()
            .flex_col()
            .w_full()
            .child(rise("maint-title", 0, page_title(TITLE).mb(px(16.))))
            .child(rise("maint-status", 1, status))
            .child(rise("maint-actions", 2, actions.mt(px(16.))))
    }
}

/// A row: the title on the left, then whatever goes on the right (added by the caller).
fn card(id: &'static str, title: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    card_with_details(id, title, Vec::new())
}

/// A row whose title has lines under it.
fn card_with_details(
    id: &'static str,
    title: impl Into<SharedString>,
    details: Vec<AnyElement>,
) -> gpui::Stateful<gpui::Div> {
    row().id(id).child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title.into()),
            )
            .children(details),
    )
}

/// The value on the right of a row.
fn value(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex_none()
        .pr(px(4.))
        .text_size(px(14.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT_DIM)
        .child(text.into())
}

/// A dim line under a row's title.
fn detail(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_size(px(12.5))
        .text_color(Theme::TEXT_DIM)
        .child(text.into())
}
