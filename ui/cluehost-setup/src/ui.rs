//! The installer window: one screen at a time, one main action per screen.
//!
//!   Start    install, update or remove: where, start with Windows (or keep settings)
//!   Working  the bar and the five phases
//!   Done     ready (or restart to finish), with what didn't work as warnings
//!   Failed   what went wrong, and the log
//!
//! Graphite surfaces, the signal blue for the one primary button, green / amber / coral only
//! for status, and DroidDeck's Rise on every screen's content.

use crate::args::{Args, Mode};
use crate::motion::{self, rise, tween_to};
use crate::plan::{self, Existing};
use crate::steps::{self, Job, Outcome, Phase, Report};
use crate::theme::Theme;
use crate::widgets::{btn, caption_button, icon, switch, BtnKind, Icon, SetupAssets, MARK_PNG};
use crate::{log, logln, system};
use gpui::prelude::*;
use gpui::{
    div, img, px, size, AnyElement, App, AppContext, Bounds, Context, Div, FocusHandle, FontWeight, Image,
    ImageFormat, KeyDownEvent, PathPromptOptions, QuitMode, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowControlArea, WindowOptions,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

const WIDTH: f32 = 600.;
const HEIGHT: f32 = 640.;

/// The process exit code, set when the window closes.
static EXIT: AtomicI32 = AtomicI32::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Start,
    Working,
    Done,
    Failed,
}

enum Msg {
    Progress(Report),
    Finished(Result<Outcome, String>),
}

pub struct Setup {
    job: Job,
    mode: Mode,
    launch: bool,
    screen: Screen,
    report: Report,
    outcome: Outcome,
    error: String,
    vibepollo: bool,
    /// The display driver's signer, when installing adds it to a store (shown before installing).
    display_notice: Option<crate::certs::Signer>,
    /// The same for the gamepad driver's signer.
    gamepad_notice: Option<crate::certs::Signer>,
    /// The virtual gamepad driver this PC already runs and that installing keeps (then nothing
    /// is trusted for it).
    gamepad_kept: Option<crate::gamepad::ActiveDriver>,
    preview: bool,
    focus: FocusHandle,
    mark: Arc<Image>,
}

/// Runs the window until it closes; returns the exit code.
pub fn run(job: Job, args: &Args) -> i32 {
    let mode = args.mode();
    let launch = args.launch;
    let preview = args.preview.clone();
    gpui::application()
        .with_assets(SetupAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui::init(cx);
            gpui::component::Theme::change(gpui::component::ThemeMode::Dark, None, cx);
            open(job, mode, launch, preview, cx);
        });
    EXIT.load(Ordering::SeqCst)
}

fn open(job: Job, mode: Mode, launch: bool, preview: Option<String>, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx))),
        titlebar: Some(TitlebarOptions {
            title: Some(if mode == Mode::Uninstall { "Remove ClueHost" } else { "ClueHost Setup" }.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        is_resizable: false,
        ..Default::default()
    };
    let opened = gpui::open_window(options, cx, move |window, cx| {
        let view = cx.new(|cx| Setup::new(job, mode, launch, preview.as_deref(), cx));
        let guard = view.clone();
        // Closing mid-install would leave half a ClueHost: the window waits for the work.
        window.on_window_should_close(cx, move |_, cx| guard.read(cx).screen != Screen::Working);
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        view
    });
    if let Err(e) = opened {
        logln!("could not open the window: {e:#}");
        EXIT.store(crate::code::FAILED, Ordering::SeqCst);
        cx.quit();
    }
}

impl Setup {
    fn new(job: Job, mode: Mode, launch: bool, preview: Option<&str>, cx: &mut Context<Self>) -> Setup {
        let mut s = Setup {
            vibepollo: plan::vibepollo_installed(),
            display_notice: job.display_trust_to_add().cloned(),
            gamepad_notice: job.gamepad_trust_to_add().cloned(),
            gamepad_kept: job.gamepad_kept().cloned(),
            job,
            mode,
            launch,
            screen: Screen::Start,
            report: Report { phase: Phase::Prepare, progress: 0. },
            outcome: Outcome::default(),
            error: String::new(),
            preview: preview.is_some(),
            focus: cx.focus_handle(),
            mark: Arc::new(Image::from_bytes(ImageFormat::Png, MARK_PNG.to_vec())),
        };
        if let Some(p) = preview {
            s.apply_preview(p);
        }
        s
    }

    /// Sample states for captures (`--preview <screen>`); nothing on the PC changes.
    fn apply_preview(&mut self, which: &str) {
        let (mode, screen) = match which {
            "install" | "install-kept" => (Mode::Install, Screen::Start),
            "update" => (Mode::Install, Screen::Start),
            "progress" => (Mode::Install, Screen::Working),
            "done" | "done-restart" | "done-warning" => (Mode::Install, Screen::Done),
            "failed" => (Mode::Install, Screen::Failed),
            "gamepad" => (Mode::Gamepad, Screen::Start),
            "uninstall" => (Mode::Uninstall, Screen::Start),
            "removing" => (Mode::Uninstall, Screen::Working),
            "removed" => (Mode::Uninstall, Screen::Done),
            _ => (self.mode, Screen::Start),
        };
        self.mode = mode;
        self.screen = screen;
        if matches!(which, "install" | "install-kept" | "progress" | "done" | "done-restart" | "done-warning" | "failed") {
            self.job.existing = Existing::Nothing;
        }
        if matches!(which, "install" | "gamepad") {
            // As on a clean PC: neither driver's certificate is trusted yet.
            use crate::certs::Signer;
            self.job.skip_drivers = false;
            self.display_notice = Some(Signer::Signed {
                thumbprint: "37E100B2B382866FA7CE04EE33FE53DF53AEDC6D".into(),
                subject: "CN=Sunshine Virtual Display Release Signing".into(),
                self_signed: true,
            });
            // A made-up thumbprint: ClueHost's real one is pinned once its certificate exists.
            let gamepad = Signer::Signed {
                thumbprint: "C1E0405700000000000000000000000000000000".into(),
                subject: "CN=ClueHost Driver Signing".into(),
                self_signed: true,
            };
            self.job.signers.gamepad = Some(gamepad.clone());
            self.gamepad_notice = Some(gamepad);
            self.gamepad_kept = None;
            self.vibepollo = false;
        }
        if which == "install-kept" {
            // A PC that already runs an equal virtual gamepad driver: it stays, nothing is trusted.
            self.job.skip_drivers = false;
            self.gamepad_notice = None;
            self.gamepad_kept = Some(crate::gamepad::ActiveDriver {
                version: [0, 1, 0, 92],
                signer: "CN=Nonary Nightly VHF Gamepad Signing".into(),
            });
        }
        if which == "update" {
            self.job.existing = Existing::Installer {
                dir: self.job.dir.clone(),
                version: "0.1.0".into(),
                autostart: true,
            };
        }
        if which == "progress" {
            self.report = Report { phase: Phase::Drivers, progress: 0.66 };
        }
        if which == "removing" {
            self.report = Report { phase: Phase::Files, progress: 0.74 };
        }
        if which == "done-restart" {
            self.outcome.restart_required = true;
        }
        if which == "done-warning" {
            self.outcome.warnings.push("The virtual gamepad driver didn't install. The log has the details.".into());
        }
        if which == "failed" {
            self.error = "Couldn't copy the files: C:\\ClueHost\\sunshine.exe is in use.".into();
        }
    }

    fn updating(&self) -> bool {
        self.mode == Mode::Install && !matches!(self.job.existing, Existing::Nothing)
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::Start {
            return;
        }
        self.screen = Screen::Working;
        cx.notify();
        if self.preview {
            return;
        }
        let (tx, rx) = async_channel::unbounded::<Msg>();
        let job = self.job.clone();
        let mode = self.mode;
        std::thread::Builder::new()
            .name("cluehost-setup-work".into())
            .spawn(move || {
                let progress_tx = tx.clone();
                let mut report = move |r: Report| {
                    let _ = progress_tx.send_blocking(Msg::Progress(r));
                };
                let result = match mode {
                    Mode::Install => steps::install(&job, &mut report),
                    Mode::Uninstall => steps::uninstall(&job, &mut report),
                    Mode::Gamepad => steps::install_gamepad(&job, &mut report),
                };
                let _ = tx.send_blocking(Msg::Finished(result));
            })
            .expect("spawn the setup thread");
        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                if this.update(cx, |s, cx| s.on_msg(msg, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_msg(&mut self, msg: Msg, cx: &mut Context<Self>) {
        match msg {
            Msg::Progress(r) => self.report = r,
            Msg::Finished(Ok(outcome)) => {
                EXIT.store(if outcome.restart_required { crate::code::RESTART } else { crate::code::OK }, Ordering::SeqCst);
                self.report.progress = 1.;
                // `--launch` with the window, or an update that closed the open app: open it as
                // soon as it's ready (it runs one copy, so the Done button opening it is harmless).
                if (self.launch || outcome.reopen_app) && self.mode == Mode::Install && !outcome.restart_required {
                    system::open_as_user(&self.job.dir.join("cluehost-app.exe"));
                }
                self.outcome = outcome;
                self.screen = Screen::Done;
            }
            Msg::Finished(Err(e)) => {
                logln!("failed: {e}");
                EXIT.store(crate::code::FAILED, Ordering::SeqCst);
                self.error = e;
                self.screen = Screen::Failed;
            }
        }
        cx.notify();
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Install here".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(picked) = paths.into_iter().next() {
                    let _ = this.update(cx, |s, cx| {
                        s.job.dir = install_folder(picked);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen == Screen::Working {
            return;
        }
        if self.screen == Screen::Start {
            EXIT.store(crate::code::CANCELLED, Ordering::SeqCst);
        }
        window.remove_window();
        cx.quit();
    }

    /// The screen's one main action (also Enter).
    fn primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.screen {
            Screen::Start => self.start(cx),
            Screen::Working => {}
            Screen::Done if self.outcome.restart_required => {
                if !self.preview {
                    system::restart_windows();
                }
                self.close(window, cx);
            }
            Screen::Done => {
                if self.mode == Mode::Install && !self.preview {
                    system::open_as_user(&self.job.dir.join("cluehost-app.exe"));
                }
                self.close(window, cx);
            }
            Screen::Failed => self.close(window, cx),
        }
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "enter" => self.primary(window, cx),
            "escape" => self.close(window, cx),
            _ => {}
        }
    }

    // ---------- Pieces ----------

    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if self.mode == Mode::Uninstall { "Remove ClueHost" } else { "ClueHost Setup" };
        div()
            .flex()
            .flex_none()
            .w_full()
            .h(px(40.))
            .child(
                div()
                    .id("caption-drag")
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .gap(px(10.))
                    .pl(px(14.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(img(self.mark.clone()).flex_none().size(px(18.)).rounded(px(5.)))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::TEXT_DIM)
                            .child(label),
                    ),
            )
            .child(caption_button(false, window, cx))
            .when(self.screen != Screen::Working, |d| d.child(caption_button(true, window, cx)))
    }

    /// The screen's title block: the mark (or a status glyph), a title and one line under it.
    fn heading(&self, lead: AnyElement, title: impl Into<SharedString>, sub: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .flex_col()
            .child(lead)
            .child(
                div()
                    .mt(px(16.))
                    .font_family(Theme::FONT_DISPLAY)
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(Theme::TEXT)
                    .child(title.into()),
            )
            .child(div().mt(px(6.)).text_size(px(14.5)).text_color(Theme::TEXT_DIM).child(sub.into()))
    }

    fn mark_lead(&self) -> AnyElement {
        img(self.mark.clone()).flex_none().size(px(56.)).rounded(px(14.)).into_any_element()
    }

    fn glyph_lead(which: Icon, color: gpui::Rgba, soft: gpui::Rgba) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(56.))
            .rounded_full()
            .bg(soft)
            .border_1()
            .border_color(motion::fade(color, 0.35))
            .child(icon(which, px(28.), color))
            .into_any_element()
    }

    /// A settings card: rows separated by the hairline.
    fn card(rows: Vec<AnyElement>) -> Div {
        let mut card = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(Theme::CARD_RADIUS)
            .bg(Theme::SURFACE)
            .border_1()
            .border_color(Theme::LINE);
        for (i, row) in rows.into_iter().enumerate() {
            card = card.child(
                div()
                    .when(i > 0, |d| d.border_t_1().border_color(Theme::LINE))
                    .child(row),
            );
        }
        card
    }

    fn row(label: &str, hint: impl Into<SharedString>, mono: bool, control: Option<AnyElement>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(18.))
            .py(px(14.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(label.to_string()))
                    .child(
                        div()
                            .mt(px(2.))
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(Theme::TEXT_DIM)
                            .when(mono, |d| d.font_family(Theme::FONT_MONO))
                            .child(hint.into()),
                    ),
            )
            .children(control)
            .into_any_element()
    }

    /// A row whose hint wraps, with a certificate (name and thumbprint, monospace) under it.
    fn detail_row(label: &str, hint: impl Into<SharedString>, certificate: Option<Vec<String>>, control: Option<AnyElement>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(18.))
            .py(px(14.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(label.to_string()))
                    .child(div().mt(px(2.)).text_size(px(12.5)).text_color(Theme::TEXT_DIM).child(hint.into()))
                    .children(certificate.map(|lines| {
                        div()
                            .mt(px(4.))
                            .flex()
                            .flex_col()
                            .text_size(px(11.5))
                            .text_color(Theme::TEXT_DIM)
                            .font_family(Theme::FONT_MONO)
                            .children(lines.into_iter().map(|l| div().child(l)))
                    })),
            )
            .children(control)
            .into_any_element()
    }

    /// A one-line note under the card: an icon and dim text, tinted by its tone.
    fn note(which: Icon, color: gpui::Rgba, text: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .text_color(Theme::TEXT_DIM)
            .child(icon(which, px(16.), color))
            .child(text.into())
    }

    // ---------- Screens ----------

    fn start_screen(&self, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let view = cx.entity().downgrade();
        let mut body: Vec<AnyElement> = Vec::new();
        let mut foot: Vec<AnyElement> = Vec::new();
        let cancel = {
            let view = view.clone();
            btn("cancel", "Cancel", BtnKind::Ghost, move |_, w, cx| {
                let _ = view.update(cx, |s, cx| s.close(w, cx));
            })
        };
        match self.mode {
            Mode::Install => {
                let (title, sub) = match &self.job.existing {
                    Existing::Nothing => ("Install ClueHost".to_string(), "Stream this PC to Clue on your tablet.".to_string()),
                    Existing::Installer { version, .. } if !version.is_empty() && version != plan::version() => (
                        "Update ClueHost".to_string(),
                        format!("{version} to {}. Settings and paired devices stay.", plan::version()),
                    ),
                    _ => ("Update ClueHost".to_string(), "Settings and paired devices stay.".to_string()),
                };
                // The driver rows need the room: no mark above the title then.
                let drivers_listed = self.display_notice.is_some()
                    || self.gamepad_notice.is_some()
                    || self.gamepad_kept.is_some()
                    || self.job.gamepad_unsigned();
                let lead = if drivers_listed { div().into_any_element() } else { self.mark_lead() };
                body.push(self.heading(lead, title, sub).into_any_element());
                let change = (!self.updating()).then(|| {
                    let view = view.clone();
                    btn("change-dir", "Change", BtnKind::Ghost, move |_, _, cx| {
                        let _ = view.update(cx, |s, cx| s.pick_folder(cx));
                    })
                    .small()
                    .into_any_element()
                });
                let toggle = {
                    let view = view.clone();
                    switch("autostart", self.job.autostart, "Start with Windows", move |on, _, cx| {
                        let on = *on;
                        let _ = view.update(cx, |s, cx| {
                            s.job.autostart = on;
                            cx.notify();
                        });
                    })
                    .into_any_element()
                };
                let mut rows = vec![
                    Self::row("Location", self.job.dir.display().to_string(), true, change),
                    Self::row(
                        "Start with Windows",
                        "The host runs in the background; the app waits in the tray.",
                        false,
                        Some(toggle),
                    ),
                ];
                // Required, so no switch, but said before installing: installing is the consent.
                if let Some(signer) = &self.display_notice {
                    rows.push(Self::detail_row(
                        "Virtual display driver",
                        "Needed to stream. Installing trusts its certificate on this PC:",
                        Some(signer.describe()),
                        None,
                    ));
                }
                if let Some(signer) = &self.gamepad_notice {
                    rows.push(Self::detail_row(
                        "Virtual gamepad driver",
                        "For controllers. Installing trusts ClueHost's certificate on this PC:",
                        Some(signer.describe()),
                        None,
                    ));
                } else if let Some(kept) = &self.gamepad_kept {
                    rows.push(Self::detail_row(
                        "Virtual gamepad driver",
                        "Already on this PC and as new as ClueHost's: it stays, and no certificate is added.",
                        Some(kept.describe()),
                        None,
                    ));
                } else if self.job.gamepad_unsigned() {
                    rows.push(Self::detail_row(
                        "Virtual gamepad driver",
                        "Not in this build: its driver isn't signed, so controllers won't work.",
                        None,
                        None,
                    ));
                }
                body.push(Self::card(rows).into_any_element());
                if self.vibepollo {
                    body.push(
                        Self::note(Icon::Info, Theme::ACCENT, "Vibepollo stays installed. ClueHost uses its own ports.")
                            .into_any_element(),
                    );
                }
                let label = if self.updating() { "Update" } else { "Install" };
                foot.push(cancel.into_any_element());
                foot.push(
                    btn("primary", label, BtnKind::Primary, move |_, _, cx| {
                        let _ = view.update(cx, |s, cx| s.start(cx));
                    })
                    .into_any_element(),
                );
            }
            Mode::Gamepad => {
                body.push(
                    self.heading(self.mark_lead(), "Install the virtual gamepad", "Controllers on Clue need this driver.")
                        .into_any_element(),
                );
                if let Some(signer) = &self.gamepad_notice {
                    body.push(
                        Self::card(vec![Self::detail_row(
                            "Its driver's certificate",
                            "Installing trusts ClueHost's certificate on this PC, in Root and TrustedPublisher:",
                            Some(signer.describe()),
                            None,
                        )])
                        .into_any_element(),
                    );
                } else if let Some(kept) = &self.gamepad_kept {
                    body.push(
                        Self::card(vec![Self::detail_row(
                            "Already installed",
                            "This PC runs a virtual gamepad driver as new as ClueHost's: installing leaves it as it is.",
                            Some(kept.describe()),
                            None,
                        )])
                        .into_any_element(),
                    );
                }
                foot.push(cancel.into_any_element());
                foot.push(
                    btn("primary", "Install", BtnKind::Primary, move |_, _, cx| {
                        let _ = view.update(cx, |s, cx| s.start(cx));
                    })
                    .into_any_element(),
                );
            }
            Mode::Uninstall => {
                body.push(
                    self.heading(
                        self.mark_lead(),
                        "Remove ClueHost",
                        "The host, its service and the app leave this PC.",
                    )
                    .into_any_element(),
                );
                let toggle = {
                    let view = view.clone();
                    switch("keep-config", self.job.keep_config, "Keep settings and paired devices", move |on, _, cx| {
                        let on = *on;
                        let _ = view.update(cx, |s, cx| {
                            s.job.keep_config = on;
                            cx.notify();
                        });
                    })
                    .into_any_element()
                };
                body.push(
                    Self::card(vec![Self::row(
                        "Keep settings and paired devices",
                        "For a later reinstall: no need to pair again.",
                        false,
                        Some(toggle),
                    )])
                    .into_any_element(),
                );
                let drivers = if self.vibepollo {
                    "The drivers stay: Vibepollo uses them too."
                } else if !self.job.gamepad_ours && self.job.gamepad_present {
                    "The virtual display driver goes too, and the certificates setup added. The virtual gamepad driver stays: it was on this PC before ClueHost."
                } else {
                    "The drivers go too, and the certificates setup added for them."
                };
                body.push(Self::note(Icon::Info, Theme::ACCENT, drivers).into_any_element());
                foot.push(cancel.into_any_element());
                foot.push(
                    btn("primary", "Remove", BtnKind::Danger, move |_, _, cx| {
                        let _ = view.update(cx, |s, cx| s.start(cx));
                    })
                    .into_any_element(),
                );
            }
        }
        (body, foot)
    }

    fn working_screen(&self, window: &mut Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let title = match self.mode {
            Mode::Uninstall => "Removing ClueHost",
            Mode::Gamepad => "Installing the virtual gamepad",
            Mode::Install if self.updating() => "Updating ClueHost",
            Mode::Install => "Installing ClueHost",
        };
        let label = |p: Phase| if self.mode == Mode::Uninstall { p.uninstall_label() } else { p.install_label() };
        let shown = tween_to("bar", self.report.progress, motion::RISE_MS, window, cx);
        let percent = (self.report.progress * 100.).round() as u32;
        let bar = div()
            .relative()
            .w_full()
            .h(px(6.))
            .rounded(px(3.))
            .bg(Theme::SURFACE_VARIANT)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .h_full()
                    .w(gpui::relative(shown.clamp(0., 1.)))
                    .rounded(px(3.))
                    .bg(Theme::ACCENT),
            );
        // The phases in the order they run (uninstall runs them in its own order).
        let order: Vec<Phase> = match self.mode {
            Mode::Uninstall => vec![Phase::Prepare, Phase::Service, Phase::Drivers, Phase::Files, Phase::Finish],
            Mode::Gamepad => vec![Phase::Drivers, Phase::Finish],
            Mode::Install => vec![Phase::Prepare, Phase::Files, Phase::Drivers, Phase::Service, Phase::Finish],
        };
        let current = order.iter().position(|p| *p == self.report.phase).unwrap_or(0);
        let steps = div().flex().flex_col().gap(px(10.)).children(order.iter().enumerate().map(|(i, p)| {
            let (dot, ink) = if i < current {
                (
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .rounded_full()
                        .bg(Theme::GOOD_SOFT)
                        .child(icon(Icon::Tick, px(13.), Theme::GOOD)),
                    Theme::TEXT,
                )
            } else if i == current {
                (
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .rounded_full()
                        .border_2()
                        .border_color(Theme::ACCENT)
                        .child(div().size(px(6.)).rounded_full().bg(Theme::ACCENT)),
                    Theme::TEXT,
                )
            } else {
                (div().size(px(18.)).rounded_full().border_2().border_color(Theme::LINE2), Theme::TEXT_DIM)
            };
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .text_size(px(13.5))
                .text_color(ink)
                .when(i == current, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(dot)
                .child(label(*p))
                .into_any_element()
        }));
        let body = vec![
            self.heading(self.mark_lead(), title, format!("{}… {percent}%", label(self.report.phase)))
                .into_any_element(),
            bar.into_any_element(),
            steps.into_any_element(),
        ];
        let foot = vec![div()
            .flex_1()
            .text_size(px(12.5))
            .text_color(Theme::TEXT_DIM)
            .child("This takes about a minute. Keep this window open.")
            .into_any_element()];
        (body, foot)
    }

    fn done_screen(&self, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let view = cx.entity().downgrade();
        let restart = self.outcome.restart_required;
        let (title, sub): (String, String) = match self.mode {
            _ if restart => (
                "Restart to finish".into(),
                "Windows needs a restart before the new drivers work.".into(),
            ),
            Mode::Install if self.updating() => (
                "ClueHost is up to date".into(),
                format!("Version {}. Paired devices can stream right away.", plan::version()),
            ),
            Mode::Install => ("ClueHost is ready".into(), "Open Clue on your tablet and pick ClueHost.".into()),
            Mode::Gamepad => ("The virtual gamepad is ready".into(), "Controllers on Clue work now.".into()),
            Mode::Uninstall if self.job.keep_config => (
                "ClueHost was removed".into(),
                format!("Settings and paired devices stay in {}.", self.job.dir.join("config").display()),
            ),
            Mode::Uninstall if self.outcome.notes.is_empty() => {
                ("ClueHost was removed".into(), "Nothing of it is left on this PC.".into())
            }
            Mode::Uninstall => ("ClueHost was removed".into(), "Its files, service and settings are gone.".into()),
        };
        let lead = if restart {
            Self::glyph_lead(Icon::Power, Theme::WARNING, Theme::WARNING_SOFT)
        } else {
            Self::glyph_lead(Icon::Tick, Theme::GOOD, Theme::GOOD_SOFT)
        };
        let mut body = vec![self.heading(lead, title, sub).into_any_element()];
        for w in &self.outcome.warnings {
            body.push(Self::note(Icon::Warning, Theme::WARNING, w.clone()).into_any_element());
        }
        for n in &self.outcome.notes {
            body.push(Self::note(Icon::Info, Theme::ACCENT, n.clone()).into_any_element());
        }
        let mut foot = Vec::new();
        let close = {
            let view = view.clone();
            move |label: &'static str, kind: BtnKind| {
                let view = view.clone();
                btn("close", label, kind, move |_, w, cx| {
                    let _ = view.update(cx, |s, cx| s.close(w, cx));
                })
                .into_any_element()
            }
        };
        let primary = |label: &'static str| {
            let view = view.clone();
            btn("primary", label, BtnKind::Primary, move |_, w, cx| {
                let _ = view.update(cx, |s, cx| s.primary(w, cx));
            })
            .into_any_element()
        };
        if restart {
            foot.push(close("Later", BtnKind::Ghost));
            foot.push(primary("Restart now"));
        } else if self.mode == Mode::Install {
            foot.push(close("Close", BtnKind::Ghost));
            foot.push(primary("Open ClueHost"));
        } else {
            foot.push(close("Close", BtnKind::Primary));
        }
        (body, foot)
    }

    fn failed_screen(&self, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let view = cx.entity().downgrade();
        let title = match self.mode {
            Mode::Uninstall => "Removal didn't finish",
            Mode::Gamepad => "The gamepad didn't install",
            Mode::Install => "Setup didn't finish",
        };
        let body = vec![
            self.heading(Self::glyph_lead(Icon::Warning, Theme::ERROR, Theme::ERROR_SOFT), title, self.error.clone())
                .into_any_element(),
            Self::note(
                Icon::Info,
                Theme::TEXT_DIM,
                "Settings and paired devices are untouched. Run setup again to retry.",
            )
            .into_any_element(),
        ];
        let log_path = log::path();
        let foot = vec![
            btn("log", "Open log", BtnKind::Ghost, move |_, _, _| {
                if let Some(p) = &log_path {
                    system::open_as_user(p);
                }
            })
            .into_any_element(),
            btn("primary", "Close", BtnKind::Primary, move |_, w, cx| {
                let _ = view.update(cx, |s, cx| s.close(w, cx));
            })
            .into_any_element(),
        ];
        (body, foot)
    }
}

/// The folder picked in the dialog, with `ClueHost` added unless it already is one.
fn install_folder(picked: PathBuf) -> PathBuf {
    let named = picked.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("ClueHost"));
    if named {
        picked
    } else {
        picked.join("ClueHost")
    }
}

impl Render for Setup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (body, foot) = match self.screen {
            Screen::Start => self.start_screen(cx),
            Screen::Working => self.working_screen(window, cx),
            Screen::Done => self.done_screen(cx),
            Screen::Failed => self.failed_screen(cx),
        };
        let key = match self.screen {
            Screen::Start => "start",
            Screen::Working => "working",
            Screen::Done => "done",
            Screen::Failed => "failed",
        };
        div()
            .id("setup")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| s.on_key(e, w, cx)))
            .flex()
            .flex_col()
            .size_full()
            .bg(Theme::BG)
            .text_color(Theme::TEXT)
            .font_family(Theme::FONT_TEXT)
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(20.))
                    .px(px(40.))
                    .pt(px(18.))
                    .children(body.into_iter().enumerate().map(|(i, el)| {
                        rise(SharedString::from(format!("{key}-{i}")), i, div().w_full().child(el))
                            .into_any_element()
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(px(10.))
                    .h(px(72.))
                    .px(px(40.))
                    .bg(Theme::SURFACE)
                    .border_t_1()
                    .border_color(Theme::LINE)
                    .children(foot),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_folder_gets_a_cluehost_subfolder() {
        assert_eq!(install_folder(PathBuf::from(r"D:\Apps")), PathBuf::from(r"D:\Apps\ClueHost"));
        assert_eq!(install_folder(PathBuf::from(r"D:\cluehost")), PathBuf::from(r"D:\cluehost"));
    }
}
