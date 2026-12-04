//! Maintenance page (DroidDeck `12.webp`): a meta line and square buttons (check for
//! updates, restart) on top, option cards for the host version, the virtual display driver,
//! software rendering (WARP) and the gamepad driver, and a side card for the update check.
//! `maintenance.status` is read when the page opens and every 5 s while it's on screen.

pub mod model;
pub mod releases;

use crate::motion::{menu_presence, rise};
use crate::theme::Theme;
use crate::widgets::{
    button, chip, confirm_popover, header_actions, icon_button, icon_tile, info_card, just_closed,
    meta_line, option_card, page_header, section_header, Dot, Icon, Kind, Size,
};
use cluehost_client::ClientHandle;
use gpui::prelude::*;
use gpui::{
    anchored, deferred, div, px, Anchor, AnyElement, AnyWindowHandle, Context, KeyDownEvent,
    SharedString, Task, Window,
};
use model::*;
use releases::ReleaseCheck;
use serde_json::json;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(5);
/// Below this content width the two columns stack. What the window spends beside the
/// content: the rail and the page's side padding.
const STACK_BELOW: f32 = 760.;
const CHROME_WIDTH: f32 = 64. + 2. * 40.;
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
    host_name: Option<String>,
    /// When the restart popover last closed on a press outside it.
    restart_closed: Option<Instant>,
}

impl MaintenanceView {
    pub fn new(client: ClientHandle, window: AnyWindowHandle, _cx: &mut Context<Self>) -> Self {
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
            host_name: None,
            restart_closed: None,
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
                        // Close the popover so the side card's error shows; Power retries.
                        this.confirm_restart = false;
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

    /// The host's name, from the shell's connection, for the meta line.
    pub fn refresh(&mut self, _cx: &mut Context<Self>) {}
    pub fn step(&mut self, _mv: crate::selection::Move, _cx: &mut Context<Self>) {}
    pub fn escape(&mut self, _cx: &mut Context<Self>) -> bool {
        false
    }
    pub fn set_host(&mut self, host: Option<String>, _version: Option<String>, cx: &mut Context<Self>) {
        self.set_host_name(host, cx);
    }

    pub fn set_host_name(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        if self.host_name != host {
            self.host_name = host;
            cx.notify();
        }
    }

    fn version(&self) -> Option<String> {
        self.status
            .as_ref()
            .map(|s| s.version.clone())
            .filter(|v| !v.is_empty())
    }

    // ---------- Render ----------

    /// DroidDeck's `12.webp` header: a dim meta line on the left, then the state of the
    /// update check and the square buttons (check for updates, restart) on the right.
    fn render_header(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let enabled = self.connected && !self.restarting && self.restart_wait.is_none();
        let can_check = !self.checking && self.status.is_some();
        let p = menu_presence(
            "restart-confirm",
            self.confirm_restart && enabled,
            window,
            cx,
        );
        let popover = p.shown.then(|| {
            confirm_popover(
                "restart-popover",
                RESTART_CONFIRM,
                RESTART,
                enabled,
                p,
                cx.listener(|this, _, _, cx| {
                    this.confirm_restart = false;
                    this.restart_failed = false;
                    cx.notify();
                }),
                cx.listener(|this, _, _, cx| this.restart(cx)),
                cx.listener(|this, _, _, cx| {
                    this.confirm_restart = false;
                    this.restart_failed = false;
                    // The press may be on Power: don't reopen on its click.
                    this.restart_closed = Some(Instant::now());
                    cx.notify();
                }),
                window,
                cx,
            )
        });
        page_header()
            .child(meta_line(meta_text(
                self.version().as_deref(),
                self.host_name.as_deref(),
            )))
            .child(
                header_actions()
                    .when(self.checking, |d| {
                        d.child(
                            div()
                                .text_size(px(15.))
                                .text_color(Theme::TEXT_DIM)
                                .child(CHECKING),
                        )
                    })
                    .child(
                        icon_button(
                            "check-updates",
                            Icon::Refresh,
                            false,
                            can_check,
                            cx.listener(|this, _, _, cx| this.check_updates(cx)),
                        )
                        .large()
                        .tooltip(CHECK_UPDATES),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                icon_button(
                                    "restart-host",
                                    Icon::Power,
                                    self.confirm_restart,
                                    enabled,
                                    cx.listener(|this, _, _, cx| {
                                        if just_closed(&mut this.restart_closed) {
                                            return;
                                        }
                                        this.confirm_restart = !this.confirm_restart;
                                        this.restart_failed = false;
                                        cx.notify();
                                    }),
                                )
                                .large()
                                .tooltip(RESTART_TITLE),
                            )
                            .children(popover.map(|el| {
                                div().absolute().right_0().top_full().child(deferred(
                                    anchored()
                                        .anchor(Anchor::TopRight)
                                        .snap_to_window_with_margin(px(8.))
                                        .child(el),
                                ))
                            })),
                    ),
            )
    }

    fn render_version(&self) -> AnyElement {
        let version = self.version().unwrap_or_else(|| UNKNOWN.to_owned());
        option_card(
            "card-version",
            icon_tile(Icon::Info, true),
            VERSION_TITLE,
            Some((version.into(), Theme::ACCENT)),
            None,
        )
        .into_any_element()
    }

    fn render_vdd(&self) -> AnyElement {
        let status = self.status.as_ref().map_or("unknown", |s| s.vdd.as_str());
        let ready = vdd_is_ready(status);
        option_card(
            "card-vdd",
            icon_tile(Icon::Monitor, ready),
            VDD_TITLE,
            None,
            None,
        )
        .child(chip(
            Some(if ready { Dot::Ok } else { Dot::Warn }),
            vdd_status_text(status),
        ))
        .into_any_element()
    }

    fn render_warp(&self) -> AnyElement {
        let text = self
            .status
            .as_ref()
            .map_or(WarpText::NotDetected, |s| warp_text(&s.warp));
        match text {
            WarpText::NotDetected => option_card(
                "card-warp",
                icon_tile(Icon::Tune, false),
                WARP_TITLE,
                Some((NOT_DETECTED.into(), Theme::TEXT_DIM)),
                None,
            )
            .into_any_element(),
            WarpText::Problem(problem) => option_card(
                "card-warp",
                icon_tile(Icon::Warning, false),
                WARP_TITLE,
                Some((WARP_FIX.into(), Theme::WARNING)),
                Some(SharedString::from(problem).into_any_element()),
            )
            .into_any_element(),
        }
    }

    fn render_vigem(&self) -> AnyElement {
        let (text, note) = match &self.status {
            None => (UNKNOWN.to_owned(), None),
            Some(status) => vigem_text(&status.vigem),
        };
        let problem = note.is_some();
        option_card(
            "card-vigem",
            icon_tile(Icon::Esports, false),
            VIGEM_TITLE,
            Some((
                text.into(),
                if problem {
                    Theme::WARNING
                } else {
                    Theme::ACCENT
                },
            )),
            note.map(|n| SharedString::from(n).into_any_element()),
        )
        .into_any_element()
    }

    /// The side card: a restart in progress or failed, else the update check.
    fn render_side(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.restart_wait.is_some() {
            return info_card(Theme::WARNING, RESTART_TITLE, RESTARTING, None).into_any_element();
        }
        if self.restart_failed {
            return info_card(Theme::ERROR, RESTART_TITLE, RESTART_FAILED, None).into_any_element();
        }
        let can_check = !self.checking && self.status.is_some();
        let (dot, title) = match &self.release {
            None => (
                Theme::TEXT_DIM,
                SharedString::from(
                    self.version()
                        .map_or_else(|| UNKNOWN.to_owned(), |v| format!("ClueHost {v}")),
                ),
            ),
            Some(check @ ReleaseCheck::Failed) => (Theme::ERROR, check.text().into()),
            Some(check @ ReleaseCheck::Available { .. }) => (Theme::ACCENT, check.text().into()),
            Some(check) => (Theme::GOOD, check.text().into()),
        };
        let release_url = match &self.release {
            Some(ReleaseCheck::Available { url, .. }) => Some(url.clone()),
            _ => None,
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .when_some(release_url, |d, url| {
                d.child(
                    button(
                        "open-release",
                        OPEN_RELEASE,
                        Kind::Primary,
                        Size::Regular,
                        true,
                        move |_, _, cx| cx.open_url(&url),
                    )
                    .icon(Icon::Download),
                )
            })
            .child(
                button(
                    "check-updates-side",
                    if self.checking {
                        CHECKING
                    } else {
                        CHECK_UPDATES
                    },
                    Kind::Secondary,
                    Size::Regular,
                    can_check,
                    cx.listener(|this, _, _, cx| this.check_updates(cx)),
                )
                .icon(Icon::Refresh),
            );
        info_card(dot, UPDATES_TITLE, title, Some(actions.into_any_element())).into_any_element()
    }
}

impl Render for MaintenanceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stacked = f32::from(window.viewport_size().width) - CHROME_WIDTH < STACK_BELOW;
        let options = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(14.))
            .child(self.render_version())
            .child(self.render_vdd())
            .child(self.render_warp())
            .child(self.render_vigem());
        div()
            .id("maintenance")
            .flex()
            .flex_col()
            .w_full()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && this.confirm_restart {
                    this.confirm_restart = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(rise("maint-header", 0, self.render_header(window, cx)))
            .child(rise(
                "maint-section",
                1,
                section_header(TITLE, "").mb(px(4.)),
            ))
            .child(rise(
                "maint-columns",
                2,
                div()
                    .flex()
                    // Side by side when there's room; the update card goes under the
                    // options in a narrow window.
                    .when(stacked, |d| d.flex_col())
                    .when(!stacked, |d| d.items_start())
                    .gap(px(20.))
                    .child(options)
                    .child(div().flex_1().min_w_0().child(self.render_side(cx))),
            ))
    }
}

/// The dim line at the top: "ClueHost 2.18.9 · DESKTOP-1".
fn meta_text(version: Option<&str>, host: Option<&str>) -> String {
    let mut text = format!("ClueHost {}", version.unwrap_or(UNKNOWN));
    if let Some(host) = host.filter(|h| !h.is_empty()) {
        text.push_str(" · ");
        text.push_str(host);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_line_names_the_version_and_the_host() {
        assert_eq!(
            meta_text(Some("2.18.9"), Some("DESK")),
            "ClueHost 2.18.9 · DESK"
        );
        assert_eq!(meta_text(Some("2.18.9"), None), "ClueHost 2.18.9");
        assert_eq!(meta_text(None, Some("")), "ClueHost Unknown");
    }
}
