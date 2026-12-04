//! The Maintenance page, in the Library's language: the 280 px column lists the sections
//! (Version, Drivers, Updates) under the host; the detail has a hero strip (the host, its
//! version and Restart host with its confirm) over the selected section's cards: the host's
//! facts, the three drivers, and the update check. `maintenance.status` is read when the
//! page opens and every 5 s while it's on screen.

pub mod model;
pub mod releases;

use crate::library::{
    body, btn, caps_label, card, confirm, drow, drow_tile, empty_state, foot_hint, kv,
    list_column, mono, notice, row_meta, section, sel_pill, sh, status_chip, status_dot,
    strip_hero, two_lines, BtnKind, ChipTone, Lead, ListRow, RowLook, LIST_PAD_TOP, LIST_W,
    ROW_H,
};
use crate::motion::{menu_presence, rise};
use crate::selection::{step, Move};
use crate::theme::Theme;
use crate::widgets::{just_closed, Icon};
use cluehost_client::ClientHandle;
use gpui::prelude::*;
use gpui::{
    anchored, deferred, div, px, Anchor, AnyElement, AnyWindowHandle, Context, FontWeight,
    SharedString, Task, Window,
};
use model::*;
use releases::ReleaseCheck;
use serde_json::json;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(5);
/// How long "Restarting…" waits for the host to come back.
const RESTART_WAIT_MAX: Duration = Duration::from_secs(30);
/// The column's SECTIONS label above the rows.
const LABEL_H: f32 = 32.;

/// Test-only (with `CLUEHOST_PIPE` set): run "Check for updates" once the status is in, and
/// open on Updates. For captures without input automation.
const TEST_CHECK_ENV: &str = "CLUEHOST_TEST_CHECK_UPDATES";

/// Test-only (with `CLUEHOST_PIPE` set): `1` opens the restart confirm, for the capture of a
/// confirm sheet without input automation.
const TEST_CONFIRM_ENV: &str = "CLUEHOST_TEST_CONFIRM_RESTART";

/// Test-only (with `CLUEHOST_PIPE` set): the section to open on (`version`, `drivers`,
/// `updates`).
const TEST_SECTION_ENV: &str = "CLUEHOST_TEST_MAINTENANCE_SECTION";

fn test_var(name: &str) -> Option<String> {
    std::env::var_os("CLUEHOST_PIPE").and_then(|_| std::env::var(name).ok())
}

pub struct MaintenanceView {
    client: ClientHandle,
    window: AnyWindowHandle,
    connected: bool,
    selected: bool,
    section: Section,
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
    /// The host's version from the connection, until the status has one.
    hello_version: Option<String>,
    /// When the restart confirm last closed on a press outside it.
    restart_closed: Option<Instant>,
}

impl MaintenanceView {
    pub fn new(client: ClientHandle, window: AnyWindowHandle, _cx: &mut Context<Self>) -> Self {
        let test_check = test_var(TEST_CHECK_ENV).is_some_and(|v| v == "1");
        let section = test_var(TEST_SECTION_ENV)
            .and_then(|id| Section::from_id(&id))
            .unwrap_or(if test_check { Section::Updates } else { Section::Version });
        MaintenanceView {
            client,
            window,
            connected: false,
            selected: false,
            section,
            status: None,
            poll: None,
            confirm_restart: test_var(TEST_CONFIRM_ENV).is_some_and(|v| v == "1"),
            restarting: false,
            restart_failed: false,
            restart_wait: None,
            restart_generation: 0,
            checking: false,
            release: None,
            test_check,
            host_name: None,
            hello_version: None,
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

    /// F5: read the status again now.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.poll = None;
        self.sync_poll(cx);
    }

    /// The arrows, Home and End: move between the sections.
    pub fn step(&mut self, mv: Move, cx: &mut Context<Self>) {
        if let Some(i) = step(Section::ALL.len(), Some(self.section.index()), mv) {
            self.set_section(Section::ALL[i], cx);
        }
    }

    fn set_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section != section {
            self.section = section;
            cx.notify();
        }
    }

    /// Esc: closes the restart confirm.
    pub fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.confirm_restart {
            return false;
        }
        self.confirm_restart = false;
        cx.notify();
        true
    }

    /// The host's name and version, from the shell's connection.
    pub fn set_host(&mut self, host: Option<String>, version: Option<String>, cx: &mut Context<Self>) {
        if self.host_name != host || self.hello_version != version {
            self.host_name = host;
            self.hello_version = version;
            cx.notify();
        }
    }

    fn version(&self) -> Option<String> {
        self.status
            .as_ref()
            .map(|s| s.version.clone())
            .filter(|v| !v.is_empty())
            .or_else(|| self.hello_version.clone().filter(|v| !v.is_empty()))
    }

    fn can_restart(&self) -> bool {
        self.connected && !self.restarting && self.restart_wait.is_none()
    }

    // ---------- Render ----------

    fn render_list_column(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = Section::ALL
            .into_iter()
            .map(|s| {
                let (glyph, dot, meta) = self.section_look(s);
                ListRow {
                    id: SharedString::from(format!("maint-{}", s.title())).into(),
                    lead: Lead::Tile { glyph, dot },
                    name: s.title().into(),
                    meta,
                    selected: self.section == s,
                    dim: false,
                    look: RowLook::Normal,
                }
                .render(window, cx)
                .on_click(cx.listener(move |t, _, _, cx| t.set_section(s, cx)))
                .into_any_element()
            })
            .collect();
        let at = self.section.index() as f32;
        let pill = sel_pill("maint-pill", Some(LIST_PAD_TOP + LABEL_H + at * ROW_H), window, cx);
        let body = div().id("maint-list").flex_1().min_h_0().overflow_y_scroll().child(
            div()
                .relative()
                .flex()
                .flex_col()
                .pt(px(LIST_PAD_TOP))
                .px(px(8.))
                .pb(px(12.))
                .children(pill)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(LABEL_H))
                        .pt(px(10.))
                        .px(px(8.))
                        .child(caps_label(SECTIONS, 11., FontWeight::SEMIBOLD, Theme::TEXT_DIM)),
                )
                .children(rows),
        );
        list_column(self.render_host_chip(), body, Some(foot_hint(HINT_TITLE, HINT_BODY).into_any_element()))
            .into_any_element()
    }

    /// The column's head: the host with its status dot and version, where the other pages
    /// have their filter.
    fn render_host_chip(&self) -> gpui::Div {
        let name = self
            .host_name
            .clone()
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| HOST_TITLE.to_owned());
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .px(px(10.))
            .rounded(Theme::CTL_RADIUS)
            .bg(Theme::BG)
            .border_1()
            .border_color(Theme::LINE)
            .child(status_dot(if self.connected { Theme::GOOD } else { Theme::TEXT_DIM }, self.connected))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(Theme::TEXT_DIM)
                    .child(if self.connected { CONNECTED } else { OFFLINE }),
            )
    }

    /// A section row's glyph, corner dot and meta.
    fn section_look(&self, s: Section) -> (Icon, Option<gpui::Rgba>, Option<AnyElement>) {
        match s {
            Section::Version => (
                Icon::Info,
                None,
                self.version().map(|v| row_meta(v, Theme::TEXT_DIM)),
            ),
            Section::Drivers => match self.status.as_ref().map(driver_issues) {
                Some(0) => (Icon::Build, None, Some(row_meta("OK", Theme::TEXT_DIM))),
                Some(n) => (
                    Icon::Build,
                    Some(Theme::WARNING),
                    Some(row_meta(issues_text(n), Theme::WARNING)),
                ),
                None => (Icon::Build, None, None),
            },
            Section::Updates => match &self.release {
                Some(ReleaseCheck::Available { .. }) => (
                    Icon::Download,
                    Some(Theme::ACCENT),
                    Some(row_meta("Available", Theme::ACCENT)),
                ),
                Some(ReleaseCheck::UpToDate(_)) => {
                    (Icon::Download, None, Some(row_meta("Up to date", Theme::TEXT_DIM)))
                }
                Some(ReleaseCheck::Failed) => {
                    (Icon::Download, None, Some(row_meta("Failed", Theme::ERROR)))
                }
                _ => (Icon::Download, None, None),
            },
        }
    }

    fn render_detail(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = (f32::from(window.viewport_size().width) - LIST_W).max(320.);
        let title = self
            .host_name
            .clone()
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| HOST_TITLE.to_owned());
        let sub = if self.connected {
            meta_text(self.version().as_deref())
        } else {
            OFFLINE_TITLE.to_owned()
        };
        let strip = strip_hero(width, TITLE, title, sub, Some(self.render_acts(window, cx)));
        let mut main: Vec<AnyElement> = Vec::new();
        if self.restart_wait.is_some() {
            main.push(
                card()
                    .child(
                        drow("restart-wait", true, false, window, cx)
                            .child(drow_tile(Icon::Power, true))
                            .child(two_lines(RESTARTING, Some(RESTART_BODY.into())))
                            .child(status_chip(ChipTone::Warn, true, RESTARTING)),
                    )
                    .into_any_element(),
            );
        } else if self.restart_failed {
            main.push(notice(RESTART_FAILED, RESTART_FAILED_BODY, None).into_any_element());
        }
        if !self.connected && self.status.is_none() {
            main.push(card().child(empty_state(OFFLINE_TITLE, OFFLINE_BODY)).into_any_element());
        } else {
            match self.section {
                Section::Version => main.push(self.render_version()),
                Section::Drivers => main.push(self.render_drivers(window, cx)),
                Section::Updates => main.push(self.render_updates(window, cx)),
            }
        }
        let main = main
            .into_iter()
            .enumerate()
            .map(|(i, el)| {
                rise(
                    SharedString::from(format!("maint-{}-{i}", self.section.title())),
                    i,
                    div().child(el),
                )
                .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(strip)
            .child(
                div()
                    .id("maint-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body(width, main, Vec::new())),
            )
            .into_any_element()
    }

    /// The strip's actions: Restart host, with its confirm under it.
    fn render_acts(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.can_restart();
        let p = menu_presence("restart-confirm", self.confirm_restart && enabled, window, cx);
        let popover = p.shown.then(|| {
            let cancel = cx.weak_entity();
            let go = cx.weak_entity();
            confirm(
                "restart-popover",
                RESTART_ASK,
                RESTART_BODY,
                RESTART,
                enabled,
                p,
                move |_, cx| {
                    cancel
                        .update(cx, |t, cx| {
                            t.confirm_restart = false;
                            cx.notify();
                        })
                        .ok();
                },
                move |_, cx| {
                    go.update(cx, |t, cx| t.restart(cx)).ok();
                },
                cx.listener(|t, _, _, cx| {
                    t.confirm_restart = false;
                    // The press may be on Restart host: don't reopen on its click.
                    t.restart_closed = Some(Instant::now());
                    cx.notify();
                }),
                window,
                cx,
            )
        });
        div()
            .relative()
            .child(
                btn(
                    "restart-host",
                    if self.restart_wait.is_some() { RESTARTING } else { RESTART_TITLE },
                    cx.listener(|t, _, _, cx| {
                        if just_closed(&mut t.restart_closed) {
                            return;
                        }
                        t.confirm_restart = !t.confirm_restart;
                        t.restart_failed = false;
                        cx.notify();
                    }),
                )
                .kind(BtnKind::Danger)
                .icon(Icon::Power)
                .enabled(enabled)
                .tip(RESTART_ABOUT, None),
            )
            .children(popover.map(|el| {
                div().absolute().right_0().top_full().child(deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window_with_margin(px(8.))
                        .child(div().pt(px(6.)).child(el)),
                ))
            }))
            .into_any_element()
    }

    fn render_version(&self) -> AnyElement {
        let version = self.version().unwrap_or_else(|| UNKNOWN.to_owned());
        let host = self
            .host_name
            .clone()
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| UNKNOWN.to_owned());
        let link = if self.connected {
            status_chip(ChipTone::Good, true, CONNECTED)
        } else {
            status_chip(ChipTone::Dim, true, OFFLINE)
        };
        section(
            sh(HOST_TITLE, None, None),
            card()
                .child(kv(true, VERSION_TITLE, mono(version)))
                .child(kv(false, "Host name", host))
                .child(kv(false, "Connection", link)),
        )
    }

    fn render_drivers(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let status = self.status.clone().unwrap_or_default();
        let ready = self.status.is_some() && vdd_is_ready(&status.vdd);
        let vdd_chip = match self.status {
            None => status_chip(ChipTone::Dim, true, UNKNOWN),
            Some(_) if ready => status_chip(ChipTone::Good, true, vdd_status_text(&status.vdd)),
            Some(_) => status_chip(ChipTone::Warn, true, vdd_status_text(&status.vdd)),
        };
        let (warp_line, warp_chip) = match warp_text(&status.warp) {
            WarpText::NotDetected => (
                SharedString::from(WARP_OK),
                status_chip(ChipTone::Dim, false, NOT_DETECTED),
            ),
            WarpText::Problem(p) => (
                SharedString::from(format!("{p} {WARP_FIX}")),
                status_chip(ChipTone::Warn, true, DETECTED),
            ),
        };
        let (vigem_value, vigem_note) = vigem_text(&status.vigem);
        let vigem_chip = if self.status.is_none() {
            status_chip(ChipTone::Dim, true, UNKNOWN)
        } else if status.vigem.installed {
            status_chip(ChipTone::Good, true, vigem_value)
        } else if vigem_note.is_some() {
            status_chip(ChipTone::Warn, true, vigem_value)
        } else {
            status_chip(ChipTone::Dim, false, vigem_value)
        };
        let row = |id: &'static str, first: bool, glyph: Icon, on: bool, title: &str, line: SharedString, chip: gpui::Div, window: &mut Window, cx: &mut Context<Self>| {
            drow(id, first, false, window, cx)
                .child(drow_tile(glyph, on))
                .child(two_lines(title.to_owned(), Some(line)))
                .child(chip)
        };
        let issues = self.status.as_ref().map(driver_issues).filter(|n| *n > 0);
        section(
            sh(DRIVERS_TITLE, issues, None),
            card()
                .child(row("drv-vdd", true, Icon::Monitor, ready, VDD_TITLE, VDD_ABOUT.into(), vdd_chip, window, cx))
                .child(row("drv-warp", false, Icon::Tune, false, WARP_TITLE, warp_line, warp_chip, window, cx))
                .child(row(
                    "drv-vigem",
                    false,
                    Icon::Esports,
                    status.vigem.installed,
                    VIGEM_TITLE,
                    vigem_note.unwrap_or(VIGEM_ABOUT).into(),
                    vigem_chip,
                    window,
                    cx,
                )),
        )
    }

    fn render_updates(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let can_check = !self.checking && self.status.is_some();
        let line: SharedString = if self.checking {
            CHECKING.into()
        } else {
            self.release.as_ref().map_or(NOT_CHECKED.into(), |r| r.text().into())
        };
        let release_url = match &self.release {
            Some(ReleaseCheck::Available { url, .. }) => Some(url.clone()),
            _ => None,
        };
        let chip = match &self.release {
            Some(ReleaseCheck::Available { .. }) => Some(status_chip(ChipTone::Plain, true, "Update")),
            Some(ReleaseCheck::UpToDate(_)) => Some(status_chip(ChipTone::Good, true, "Up to date")),
            Some(ReleaseCheck::Failed) => Some(status_chip(ChipTone::Err, true, "Failed")),
            _ => None,
        };
        let version = self.version().unwrap_or_else(|| UNKNOWN.to_owned());
        let acts = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .children(chip)
            .when_some(release_url.clone(), |d, url| {
                d.child(
                    btn("open-release", OPEN_RELEASE, move |_, _, cx| cx.open_url(&url))
                        .kind(BtnKind::Primary)
                        .icon(Icon::Download),
                )
            })
            .child(
                btn(
                    "check-updates",
                    if self.checking { CHECKING } else { CHECK_UPDATES },
                    cx.listener(|t, _, _, cx| t.check_updates(cx)),
                )
                .icon(Icon::Refresh)
                .enabled(can_check),
            );
        section(
            sh(UPDATES_TITLE, None, None),
            card().child(
                drow("upd-row", true, false, window, cx)
                    .child(drow_tile(Icon::Download, release_url.is_some()))
                    .child(two_lines(format!("ClueHost {version}"), Some(line)))
                    .child(acts),
            ),
        )
    }
}

impl Render for MaintenanceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.render_list_column(window, cx);
        let detail = self.render_detail(window, cx);
        div().id("maintenance").flex().size_full().child(list).child(detail)
    }
}

/// The strip's line: "ClueHost 2.18.9 · checked every 5 s".
fn meta_text(version: Option<&str>) -> String {
    format!("ClueHost {} · Status read every 5 s", version.unwrap_or(UNKNOWN))
}

/// The Drivers row's meta: "1 issue", "2 issues".
fn issues_text(n: usize) -> String {
    if n == 1 {
        "1 issue".to_owned()
    } else {
        format!("{n} issues")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_line_names_the_version() {
        assert_eq!(meta_text(Some("2.18.9")), "ClueHost 2.18.9 · Status read every 5 s");
        assert_eq!(meta_text(None), "ClueHost Unknown · Status read every 5 s");
    }

    #[test]
    fn issues_are_counted_in_words() {
        assert_eq!(issues_text(1), "1 issue");
        assert_eq!(issues_text(3), "3 issues");
    }
}
