//! The macOS host of `hex` control commands ([`crate::control`]). The main
//! thread answers what it owns (the window, the menu bar's meeting state,
//! settings saves) and hands commands that wait on the listener or the
//! window to a short-lived thread, so a slow answer never stalls the run loop.
//! Commands only the listener answers (`hex dictation`, `hex paste-last`)
//! skip the main thread: the control thread hands them over at once
//! ([`answer_off_main`]).

use std::sync::mpsc::{self, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use crate::app_settings::AppSettings;
use crate::control::{
    self, CaptureReport, CaptureSnapshot, CaptureState, ControlCall, ControlCommand, ControlError,
    ControlReply, ControlResponse, FeatureReport, ListenerReport, MeetingReport, Pane,
    PermissionReport, StatusReport, WindowReport, settings,
};
use crate::desktop::host::{DesktopAction, DesktopUpdateStatus};
use crate::desktop::onboarding::PermissionState;
use crate::meeting::watcher::{ControllerEvent, MeetingMenuState};
use crate::recognition::RecognitionControl;
use crate::rune_ui::{Destination, Ui};

use super::{Pump, Request, RuntimeHandle, show, window_visible};

/// How long a command waits for the listener's answer.
const LISTENER_TIMEOUT: Duration = Duration::from_secs(3);
const WINDOW_TIMEOUT: Duration = Duration::from_secs(1);
/// How long `meetings record|stop` and `model use` wait to confirm, inside
/// the local API's own control deadline.
const CONFIRM_WAIT: Duration = Duration::from_secs(8);
/// Lets the local API write the reply before Hex quits.
const QUIT_GRACE: Duration = Duration::from_millis(250);

/// A `meetings record|stop` waiting for the controller to confirm.
pub(super) struct MeetingWaiter {
    stop: bool,
    reply: SyncSender<ControlResponse>,
    deadline: Instant,
}

impl Pump {
    pub(super) fn control(&mut self, call: ControlCall) {
        let ControlCall { request, reply } = call;
        let answer = match control::check_version(&request) {
            Ok(()) => self.answer(request.command, &reply),
            Err(error) => Some(error.into()),
        };
        if let Some(answer) = answer {
            let _ = reply.send(answer.into());
        }
    }

    /// Answers now, or returns `None` once a thread or waiter owns `reply`.
    fn answer(
        &mut self,
        command: ControlCommand,
        reply: &SyncSender<ControlResponse>,
    ) -> Option<ControlReply> {
        let runtime = self.runtime.clone();
        let command = match listener_command(&runtime, command, reply) {
            Ok(()) => return None,
            Err(command) => command,
        };
        match command {
            ControlCommand::Status => {
                let meeting = meeting_report(&self.meeting_state);
                let window = self.window.clone();
                background(reply, move || status(&runtime, &window, meeting));
                None
            }
            ControlCommand::Quit { force } | ControlCommand::Restart { force } => {
                let restart = matches!(command, ControlCommand::Restart { .. });
                let meeting = meeting_report(&self.meeting_state);
                let reply = reply.clone();
                spawn(move || {
                    let capture = capture_snapshot(&runtime);
                    let answer = control::check_quit(&meeting, capture, force).and_then(|()| {
                        if restart && !crate::desktop::onboarding::spawn_relaunch() {
                            return Err(ControlError::new(
                                "unsupported",
                                "only an installed Hex.app can restart itself; quit it and open \
                                 it again",
                            ));
                        }
                        Ok(())
                    });
                    let quitting = answer.is_ok();
                    let _ = reply.send(
                        match answer {
                            Ok(()) if restart => ControlReply::done("Restarting Hex"),
                            Ok(()) => ControlReply::done("Quitting Hex"),
                            Err(error) => error.into(),
                        }
                        .into(),
                    );
                    if quitting {
                        thread::sleep(QUIT_GRACE);
                        super::quit();
                    }
                });
                None
            }
            #[cfg(hex_capture)]
            ControlCommand::ScrawlCapture { action } => {
                background(reply, move || {
                    listener_ready(&runtime)?;
                    ask(&runtime, |reply| RecognitionControl::ScrawlCapture {
                        action,
                        reply,
                    })
                });
                None
            }
            #[cfg(hex_capture)]
            ControlCommand::ScrawlCaptureList { limit } => {
                background(reply, move || crate::capture_host::list_captures(limit));
                None
            }
            #[cfg(hex_capture)]
            ControlCommand::ScrawlCaptureShow { capture } => {
                background(reply, move || crate::capture_host::show_capture(&capture));
                None
            }
            #[cfg(hex_capture)]
            ControlCommand::ScrawlCaptureSend {
                capture,
                to,
                always,
            } => {
                background(reply, move || {
                    listener_ready(&runtime)?;
                    crate::capture_host::send_capture(&capture, to, always)
                });
                None
            }
            #[cfg(hex_capture)]
            ControlCommand::ScrawlCaptureUndo => {
                background(reply, move || {
                    listener_ready(&runtime)?;
                    ask(&runtime, |reply| RecognitionControl::CaptureCommand {
                        command: crate::capture_host::CaptureCommand::Undo,
                        reply,
                    })
                });
                None
            }
            #[cfg(hex_capture)]
            ControlCommand::ScrawlCaptureRoute { capture, ask_jev } => {
                background(reply, move || {
                    crate::capture_host::explain_capture(&capture, ask_jev)
                });
                None
            }
            #[cfg(not(hex_capture))]
            ControlCommand::ScrawlCapture { .. }
            | ControlCommand::ScrawlCaptureList { .. }
            | ControlCommand::ScrawlCaptureShow { .. }
            | ControlCommand::ScrawlCaptureSend { .. }
            | ControlCommand::ScrawlCaptureUndo
            | ControlCommand::ScrawlCaptureRoute { .. } => Some(ControlReply::error(
                "unsupported",
                "this build has no capture engine: it is a build option (`--features capture`), off in public builds",
            )),
            ControlCommand::Dictation { .. } | ControlCommand::PasteLast => {
                unreachable!("listener_command answers it")
            }
            ControlCommand::TypedText => Some(ControlReply::error(
                "unsupported",
                "Transform typed text is Linux only",
            )),
            ControlCommand::Screenshot { pick } => screenshot(pick, reply),
            ControlCommand::MeetingRecord { title } => self.meeting(false, title, reply),
            ControlCommand::MeetingStop => self.meeting(true, None, reply),
            ControlCommand::MeetingDelete { id } => {
                Some(control::meeting_deleted(crate::meeting::delete(&id)))
            }
            ControlCommand::MeetingImport { path } => Some(self.import(&path)),
            ControlCommand::MeetingCopyLast => Some(
                crate::meeting::latest_transcript_markdown()
                    .and_then(|markdown| {
                        arboard::Clipboard::new()?.set_text(markdown)?;
                        Ok(())
                    })
                    .map(|()| ControlReply::done("Copied the last meeting transcript"))
                    .unwrap_or_else(|error| {
                        ControlReply::error("failed", format!("couldn't copy it: {error:#}"))
                    }),
            ),
            ControlCommand::SettingsGet { key } => Some(reply_with(load().and_then(|settings| {
                Ok(ControlReply::Settings {
                    settings: match key {
                        Some(key) => settings::get(&settings, &key)?,
                        None => settings::list(&settings),
                    },
                })
            }))),
            ControlCommand::SettingsSet { key, value } => {
                Some(reply_with(self.set_setting(&key, &value)))
            }
            ControlCommand::SettingsApply { values } => {
                Some(reply_with(self.apply_settings(&values)))
            }
            ControlCommand::ModelList => {
                Some(reply_with(load().map(|settings| ControlReply::Models {
                    models: control::model_infos(&settings),
                })))
            }
            ControlCommand::ModelUse { model, language } => {
                let (selection, changed) = match load().and_then(|settings| {
                    let selection =
                        control::model_selection(&settings, &model, language.as_deref())?;
                    let changed = settings.transcription != selection;
                    Ok((selection, changed))
                }) {
                    Ok(chosen) => chosen,
                    Err(error) => return Some(error.into()),
                };
                start_model_use(runtime, selection, changed, reply)
            }
            ControlCommand::ModelSwitch => {
                use crate::transcription::other_model;
                let settings = match load() {
                    Ok(settings) => settings,
                    Err(error) => return Some(error.into()),
                };
                let capture = match capture_snapshot(&runtime) {
                    Ok(capture) => capture,
                    Err(error) => return Some(error.into()),
                };
                if capture.recording.is_some() || capture.pending_jobs > 0 {
                    return Some(ControlReply::error(
                        "busy",
                        "Hex is dictating; try again once it finishes",
                    ));
                }
                let plan = match other_model::planned(&settings) {
                    Ok(Some(plan)) => plan,
                    Ok(None) => {
                        return Some(ControlReply::unchanged(format!(
                            "Already using {} · {}",
                            crate::transcription::models::definition(settings.transcription.model)
                                .name,
                            crate::transcription::models::language_name(
                                &settings.transcription.language
                            )
                        )));
                    }
                    Err(error) => return Some(switch_error_reply(error)),
                };
                if let Err(error) = runtime.send(Request::SwapModel) {
                    return Some(ControlReply::error("unavailable", error.to_string()));
                }
                let selection = crate::transcription::models::TranscriptionSelection {
                    model: plan.to.model,
                    language: plan.to.language,
                };
                background(reply, move || wait_for_model(&runtime, &selection));
                None
            }
            ControlCommand::WindowShow { pane } => Some(reply_with(self.show_window(pane))),
            ControlCommand::WindowHide => Some(if window_visible() {
                self.window.close();
                ControlReply::done("Closed the window")
            } else {
                ControlReply::unchanged("The window isn't open")
            }),
            ControlCommand::OnboardingReset => {
                show(&self.window, Destination::Settings);
                let window = self.window.clone();
                background(reply, move || restart_onboarding(&window));
                None
            }
            ControlCommand::HistoryClear => Some(reply_with(clear_history(&runtime))),
            ControlCommand::LaunchAtLogin { enabled } => {
                background(reply, move || launch_at_login(enabled));
                None
            }
            ControlCommand::CheckForUpdates => Some(match crate::macos_rune::update_status() {
                DesktopUpdateStatus::Managed => {
                    ControlReply::error("unsupported", "updates are managed by your organization")
                }
                DesktopUpdateStatus::Unavailable | DesktopUpdateStatus::SourceBuild => {
                    ControlReply::error("unavailable", "this Hex build doesn't update itself")
                }
                _ => match crate::macos_rune::update_action(&DesktopAction::CheckForUpdates) {
                    Ok(()) => ControlReply::done("Checking for updates; Hex shows what it finds"),
                    Err(error) => ControlReply::error("unavailable", format!("{error:#}")),
                },
            }),
            ControlCommand::VocabularyList => Some(reply_with(load().map(|settings| {
                ControlReply::Vocabulary {
                    entries: settings.vocabulary,
                }
            }))),
            ControlCommand::VocabularyAdd { .. } | ControlCommand::VocabularyRemove { .. } => {
                Some(reply_with(self.edit_vocabulary(&command)))
            }
        }
    }

    /// Saves a vocabulary edit as the window would, then lets the runtime and
    /// an open window adopt it.
    fn edit_vocabulary(&mut self, command: &ControlCommand) -> Result<ControlReply, ControlError> {
        let mut settings = load()?;
        let base = settings.clone();
        let reply = control::edit_vocabulary(&mut settings.vocabulary, command)?;
        if matches!(reply, ControlReply::Done { changed: true, .. }) {
            base.update(&settings).map_err(|error| {
                ControlError::new("internal", format!("couldn't save: {error:#}"))
            })?;
            let _ = self.runtime.send(Request::ReloadSettings);
        }
        Ok(reply)
    }

    fn meeting(
        &mut self,
        stop: bool,
        title: Option<String>,
        reply: &SyncSender<ControlResponse>,
    ) -> Option<ControlReply> {
        if !crate::app_settings::meetings_enabled() {
            return Some(ControlReply::error(
                "feature-off",
                crate::app_settings::meetings_off_reason(),
            ));
        }
        let request = match control::meetings::plan(&self.meeting_state, stop, title) {
            Ok(request) => request,
            Err(reply) => return Some(reply),
        };
        if let Err(error) = self.runtime.meeting(request) {
            return Some(ControlReply::error("unavailable", error));
        }
        self.meeting_waiters.push(MeetingWaiter {
            stop,
            reply: reply.clone(),
            deadline: Instant::now() + CONFIRM_WAIT,
        });
        None
    }

    /// `hex import <file>`, as the Meetings pane's Import audio or video…
    /// does.
    fn import(&mut self, path: &std::path::Path) -> ControlReply {
        if !crate::app_settings::meetings_enabled() {
            return ControlReply::error("feature-off", crate::app_settings::meetings_off_reason());
        }
        match control::meetings::import_plan(&self.meeting_state, path) {
            Ok(request) => match self.runtime.meeting(request) {
                Ok(()) => control::meetings::importing(path),
                Err(error) => ControlReply::error("unavailable", error),
            },
            Err(reply) => reply,
        }
    }

    /// Confirms waiting `meetings record|stop` commands from the
    /// controller's events, or once they wait too long.
    pub(super) fn settle_meeting_waiters(&mut self, event: Option<&ControllerEvent>) {
        let now = Instant::now();
        self.meeting_waiters.retain(|waiter| {
            let answer = match (event, waiter.stop) {
                (Some(ControllerEvent::RecordingStarted { title, .. }), false) => {
                    ControlReply::done(format!(
                        "Recording “{title}”; `hex meetings stop` stops and transcribes it"
                    ))
                }
                // A stop replies once the recorder has begun transcribing,
                // as `hex meetings stop` documents, or once it discarded a
                // recording with no speech; Stopping only says it is on its
                // way there.
                (Some(ControllerEvent::Discarded(_)), true) => {
                    ControlReply::done("Stopped recording; it had no speech and went to the Trash")
                }
                (Some(ControllerEvent::Transcribing | ControllerEvent::Finished(_)), true) => {
                    ControlReply::done("Stopped recording; transcribing the meeting")
                }
                (Some(ControllerEvent::Failed { title, error }), _) => {
                    ControlReply::error("failed", format!("{title}: {error}"))
                }
                _ if now >= waiter.deadline => ControlReply::done(if waiter.stop {
                    "Asked the meeting to stop; `hex status` shows when it's transcribing"
                } else {
                    "Hex is starting the recording; `hex status` shows when it's recording"
                }),
                _ => return true,
            };
            let _ = waiter.reply.send(answer.into());
            false
        });
    }

    /// Saves one setting as the window would, then lets the runtime, the
    /// listener, and an open window adopt it.
    fn set_setting(&mut self, key: &str, value: &str) -> Result<ControlReply, ControlError> {
        if let Some(error) = settings::unavailable(key) {
            return Err(error);
        }
        let before = load()?;
        let change = settings::apply(&before, key, value, &crate::rune_ui::shortcut_rules())?;
        self.commit(&before, change, || format!("{key} is already {value}"))
    }

    fn apply_settings(
        &mut self,
        values: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<ControlReply, ControlError> {
        let before = load()?;
        let change = settings::apply_all(&before, values, &crate::rune_ui::shortcut_rules())?;
        self.commit(&before, change, || {
            "Every setting already has its value".into()
        })
    }

    /// Saves a validated change, reloads it, and carries out its effects.
    fn commit(
        &mut self,
        before: &AppSettings,
        change: settings::Change,
        unchanged: impl FnOnce() -> String,
    ) -> Result<ControlReply, ControlError> {
        if !change.changed(before) {
            return Ok(ControlReply::unchanged(unchanged()));
        }
        before
            .update(&change.settings)
            .map_err(|error| ControlError::new("internal", format!("couldn't save: {error:#}")))?;
        let _ = self.runtime.send(Request::ReloadSettings);
        for effect in change.effects {
            match effect {
                // An open window keeps the Dock icon; closing it applies this.
                settings::Effect::DockIcon if !window_visible() => {
                    crate::macos_rune::set_dock_icon_visible(
                        crate::app_settings::dock_icon_visible(
                            change.settings.show_dock_icon,
                            crate::macos_rune::status_item::installed(),
                        ),
                    );
                }
                settings::Effect::DockIcon => {}
                settings::Effect::CheckForUpdates => {
                    let _ = crate::macos_rune::update_action(&DesktopAction::CheckForUpdates);
                }
            }
        }
        Ok(ControlReply::done(change.message))
    }

    fn show_window(&mut self, pane: Option<Pane>) -> Result<ControlReply, ControlError> {
        let destination = match pane {
            None | Some(Pane::Settings) => Destination::Settings,
            Some(Pane::Models) => Destination::Models,
            Some(Pane::Modes) => Destination::Modes,
            Some(Pane::History) => Destination::History,
            // While Meetings is off the pane shows its opt-in.
            Some(Pane::Meetings) => Destination::Meetings(None),
        };
        show(&self.window, destination);
        Ok(ControlReply::done("Opened the window"))
    }
}

fn reply_with(result: Result<ControlReply, ControlError>) -> ControlReply {
    result.unwrap_or_else(ControlReply::from)
}

fn spawn(work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new()
        .name("hex-control".into())
        .spawn(work)
    {
        tracing::error!(%error, "could not start a control thread");
    }
}

/// Answers a call that needs only the listener (`hex dictation`, `hex
/// paste-last`) from a thread of its own, or returns it for the main thread,
/// whose pump drains its channels on a timer.
pub(super) fn answer_off_main(runtime: &RuntimeHandle, call: ControlCall) -> Option<ControlCall> {
    let ControlCall { mut request, reply } = call;
    if control::check_version(&request).is_err() {
        return Some(ControlCall { request, reply });
    }
    match listener_command(runtime, request.command, &reply) {
        Ok(()) => None,
        Err(command) => {
            request.command = command;
            Some(ControlCall { request, reply })
        }
    }
}

/// Hands a command the listener answers to a thread that waits for it, or
/// gives the command back.
fn listener_command(
    runtime: &RuntimeHandle,
    command: ControlCommand,
    reply: &SyncSender<ControlResponse>,
) -> Result<(), ControlCommand> {
    let runtime = runtime.clone();
    match command {
        ControlCommand::Dictation {
            action,
            print: true,
            raw,
        } => background(reply, move || {
            let action = control::check_flags(action, true, raw)?;
            let printing_start = action == control::CaptureAction::Start;
            listener_ready(&runtime)?;
            let (print, printed) = control::PrintReply::channel();
            // A printing start answers only when its dictation ends; a
            // printing stop answers once the recording stopped.
            let wait = if printing_start {
                control::PRINT_START_WAIT
            } else {
                control::PRINT_WAIT
            };
            match ask(&runtime, |reply| RecognitionControl::Capture {
                action,
                print: Some(print),
                raw: printing_start && raw,
                reply,
            })? {
                ControlReply::Done { .. } => Ok(control::await_printed(&printed, wait)),
                refused => Ok(refused),
            }
        }),
        ControlCommand::Dictation { action, raw, .. } => background(reply, move || {
            let action = control::check_flags(action, false, raw)?;
            listener_ready(&runtime)?;
            ask(&runtime, |reply| RecognitionControl::Capture {
                action,
                print: None,
                raw,
                reply,
            })
        }),
        ControlCommand::PasteLast => background(reply, move || {
            listener_ready(&runtime)?;
            ask(&runtime, |reply| RecognitionControl::PasteLast {
                reply: Some(reply),
            })
        }),
        command => return Err(command),
    }
    Ok(())
}

/// Answers `reply` from a thread; a dropped reply reads as `control-unavailable`.
/// `hex screenshot`: the display under the pointer, saved and copied as
/// the shortcut's shots are, or with `pick` the picker.
fn screenshot(pick: bool, reply: &SyncSender<ControlResponse>) -> Option<ControlReply> {
    #[cfg(hex_capture)]
    {
        if !crate::labs::screenshots() {
            return Some(ControlReply::error(
                "disabled",
                "Labs › Screenshots is off; turn it on with `hex settings set labs.screenshots on`",
            ));
        }
        if pick {
            return Some(if crate::screenshots::begin() {
                ControlReply::done("Opened the screenshot picker")
            } else {
                ControlReply::unchanged("The screenshot picker is already open")
            });
        }
        background(reply, || {
            crate::screenshots::shoot_display()
                .map(|path| ControlReply::done(path.display().to_string()))
                .map_err(|error| ControlError::new("failed", format!("{error:#}")))
        });
        None
    }
    #[cfg(not(hex_capture))]
    {
        let _ = (pick, reply);
        Some(ControlReply::error(
            "unsupported",
            "this build has no screenshots",
        ))
    }
}

fn background(
    reply: &SyncSender<ControlResponse>,
    work: impl FnOnce() -> Result<ControlReply, ControlError> + Send + 'static,
) {
    let reply = reply.clone();
    spawn(move || {
        let _ = reply.send(reply_with(work()).into());
    });
}

/// A refused `hex model switch`, with the code the CLI prints.
fn switch_error_reply(error: crate::transcription::other_model::SwitchError) -> ControlReply {
    ControlReply::error("unavailable", error.message())
}

fn load() -> Result<AppSettings, ControlError> {
    AppSettings::load().map_err(|error| {
        ControlError::new("internal", format!("couldn't read settings: {error:#}"))
    })
}

fn listener_ready(runtime: &RuntimeHandle) -> Result<(), ControlError> {
    let published = runtime.published();
    let listener = published.as_ref().map(|published| &published.listener);
    if listener.is_some_and(|listener| listener.running) {
        return Ok(());
    }
    if let Some(failure) = listener.and_then(|listener| listener.warning.as_ref()) {
        return Err(ControlError::new(
            "listener-stopped",
            format!("the listener stopped ({failure}); restart Hex"),
        ));
    }
    Err(ControlError::new(
        "not-ready",
        "Hex is waiting for setup (permissions or the API key); run `hex status`",
    ))
}

/// Sends the listener a control and waits for its answer.
fn ask<T: Send + 'static>(
    runtime: &RuntimeHandle,
    build: impl FnOnce(SyncSender<T>) -> RecognitionControl,
) -> Result<T, ControlError> {
    let (sender, receiver) = mpsc::sync_channel(1);
    runtime
        .recognition(build(sender))
        .map_err(|error| ControlError::new("busy", error))?;
    receiver.recv_timeout(LISTENER_TIMEOUT).map_err(|_| {
        ControlError::new(
            "unavailable",
            "the listener didn't answer in time; check `hex status`",
        )
    })
}

/// What records now; a listener still waiting for setup records nothing.
fn capture_snapshot(runtime: &RuntimeHandle) -> Result<CaptureSnapshot, ControlError> {
    if listener_ready(runtime).is_err() {
        return Ok(CaptureSnapshot::default());
    }
    ask(runtime, |reply| RecognitionControl::CaptureStatus { reply })
}

fn clear_history(runtime: &RuntimeHandle) -> Result<ControlReply, ControlError> {
    let history = runtime
        .history()
        .ok_or_else(|| ControlError::new("unavailable", "history couldn't be opened"))?;
    let count = history.search("").len();
    let rollup = history.has_usage();
    if count == 0 && !rollup {
        return Ok(ControlReply::unchanged("History is already empty"));
    }
    history
        .clear()
        .map_err(|error| ControlError::new("failed", format!("couldn't clear history: {error}")))?;
    if count == 0 {
        return Ok(ControlReply::done("Cleared history stats"));
    }
    Ok(ControlReply::done(format!(
        "Cleared {count} dictation{}",
        if count == 1 { "" } else { "s" }
    )))
}

/// The signed app's `SMAppService` registration; an open Settings window
/// picks the change up on its next status poll.
fn launch_at_login(enabled: Option<bool>) -> Result<ControlReply, ControlError> {
    use crate::desktop::login_item::LoginItemStatus;

    let describe = |status| match status {
        LoginItemStatus::Enabled => "on",
        LoginItemStatus::Disabled => "off",
        LoginItemStatus::RequiresApproval => {
            "waiting for approval in System Settings › General › Login Items"
        }
    };
    let before = crate::desktop::login_item::set_now(None)
        .map_err(|error| ControlError::new("failed", format!("{error:#}")))?;
    let Some(enabled) = enabled else {
        return Ok(ControlReply::unchanged(format!(
            "Launch at login is {}",
            describe(before)
        )));
    };
    if (before != LoginItemStatus::Disabled) == enabled {
        return Ok(ControlReply::unchanged(format!(
            "Launch at login is already {}",
            describe(before)
        )));
    }
    let bundled = std::env::current_exe().is_ok_and(|executable| {
        executable
            .ancestors()
            .nth(3)
            .is_some_and(|path| path.extension().is_some_and(|extension| extension == "app"))
    });
    if !bundled {
        return Err(ControlError::new(
            "unsupported",
            "only an installed Hex.app can launch at login",
        ));
    }
    let after = crate::desktop::login_item::set_now(Some(enabled)).map_err(|error| {
        ControlError::new(
            "failed",
            format!("couldn't change launch at login: {error:#}"),
        )
    })?;
    Ok(ControlReply::done(format!(
        "Launch at login is {}",
        describe(after)
    )))
}

/// What `hex model use` asks the runtime: the same choice the window's
/// language menu makes.
fn use_request(selection: crate::transcription::models::TranscriptionSelection) -> Request {
    Request::ChooseModel {
        model: selection.model,
        language: selection.language,
    }
}

/// Admit on the main thread, even for an unchanged selection, before spawning
/// the waiter. An idempotent manual choice still cancels a keyboard or app
/// switch that waits for its debounce.
fn start_model_use(
    runtime: RuntimeHandle,
    selection: crate::transcription::models::TranscriptionSelection,
    changed: bool,
    reply: &SyncSender<ControlResponse>,
) -> Option<ControlReply> {
    if let Err(error) = runtime.send(use_request(selection.clone())) {
        return Some(ControlReply::error("unavailable", error.to_string()));
    }
    if !changed {
        return Some(ControlReply::unchanged(control::model_use_message(
            &selection, false,
        )));
    }
    background(reply, move || wait_for_model(&runtime, &selection));
    None
}

/// Waits for the runtime to save an already-admitted choice without blocking
/// AppKit. Nothing is downloaded or loaded, so that is its next turn.
fn wait_for_model(
    runtime: &RuntimeHandle,
    selection: &crate::transcription::models::TranscriptionSelection,
) -> Result<ControlReply, ControlError> {
    let started = Instant::now();
    while started.elapsed() < CONFIRM_WAIT {
        thread::sleep(Duration::from_millis(20));
        let Some(published) = runtime.published() else {
            continue;
        };
        if published.settings.transcription == *selection {
            return Ok(ControlReply::done(control::model_use_message(
                selection, true,
            )));
        }
        // An error published before this choice was admitted says nothing
        // about it, so only one that outlives the runtime's turn counts.
        if let Some(error) = &published.transcription.error
            && started.elapsed() > Duration::from_secs(1)
        {
            return Err(ControlError::new(
                "failed",
                format!("couldn't change the transcription language: {error}"),
            ));
        }
    }
    Err(ControlError::new(
        "unavailable",
        "Hex didn't apply the language in time; check `hex status`",
    ))
}

fn meeting_report(state: &MeetingMenuState) -> MeetingReport {
    control::meetings::report(state)
}

/// The pane the window shows, asked on the UI thread.
fn current_pane(window: &rune::AppHandle<Ui>) -> Option<String> {
    let (sender, receiver) = mpsc::sync_channel(1);
    window.update(move |ui, _| {
        let _ = sender.send(crate::rune_ui::current_pane(ui));
    });
    receiver.recv_timeout(WINDOW_TIMEOUT).ok().map(String::from)
}

fn restart_onboarding(window: &rune::AppHandle<Ui>) -> Result<ControlReply, ControlError> {
    let (sender, receiver) = mpsc::sync_channel(1);
    window.update(move |ui, tx| {
        let _ = sender.send(crate::rune_ui::restart_onboarding(ui, tx));
    });
    match receiver.recv_timeout(CONFIRM_WAIT) {
        Ok(Ok(())) => Ok(ControlReply::done("Opened onboarding")),
        Ok(Err(why)) => Err(ControlError::new("unsupported", why)),
        Err(_) => Err(ControlError::new(
            "unavailable",
            "the window didn't answer; try again",
        )),
    }
}

fn permission(state: PermissionState) -> String {
    match state {
        PermissionState::Ready => "ready",
        PermissionState::NeedsRequest => "needs-request",
        PermissionState::NeedsSettings => "needs-settings",
        PermissionState::NeedsRestart => "needs-restart",
    }
    .into()
}

fn status(
    runtime: &RuntimeHandle,
    window: &rune::AppHandle<Ui>,
    meeting: MeetingReport,
) -> Result<ControlReply, ControlError> {
    let published = runtime
        .published()
        .ok_or_else(|| ControlError::new("not-ready", "Hex is still starting; try again"))?;
    // A stopped listener cannot say what it was doing.
    let snapshot = match &published.listener.warning {
        Some(failure) => Err(ControlError::new("listener-stopped", failure.clone())),
        None => capture_snapshot(runtime),
    };
    let microphone_unavailable = snapshot
        .as_ref()
        .is_ok_and(|snapshot| snapshot.microphone_unavailable);
    let capture = match snapshot {
        Ok(snapshot) => CaptureReport::from(snapshot),
        Err(_) => CaptureReport {
            state: CaptureState::Unknown,
            ..Default::default()
        },
    };
    let open = window.is_visible();
    let settings = &published.settings;
    let setup = crate::desktop::onboarding::status(&settings.transcription);
    Ok(ControlReply::Status(Box::new(StatusReport {
        app_version: crate::VERSION.into(),
        pid: std::process::id(),
        memory_footprint_bytes: control::memory_footprint(),
        listener: ListenerReport {
            running: published.listener.running,
            status: if microphone_unavailable {
                "No microphone".into()
            } else {
                published.listener.status.to_string()
            },
            shortcuts: Vec::new(),
        },
        capture,
        meeting,
        model: control::model_report(
            &settings.transcription,
            published.transcription.error.clone(),
        ),
        features: FeatureReport {
            meetings: crate::app_settings::meetings_enabled(),
            release_microphone_while_idle: settings.release_microphone_while_idle,
            history_retention: serde_json::to_value(settings.history_retention)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default(),
        },
        permissions: PermissionReport {
            ready: setup.ready(),
            microphone: permission(setup.microphone),
            accessibility: permission(setup.accessibility),
            transcription_model: setup.transcription_model,
        },
        window: WindowReport {
            open,
            pane: open.then(|| current_pane(window)).flatten(),
        },
        update: control::update_label(&published.update_status).into(),
        labs: crate::labs::active_names(settings),
        capabilities: crate::rune_ui::capabilities(),
    })))
}

#[cfg(test)]
mod tests {
    use crate::transcription::models::{TranscriptionModelId, TranscriptionSelection};

    #[test]
    fn model_use_applies_the_exact_selection() {
        let mut runtime = super::super::runtime::Runtime {
            settings: Default::default(),
            transcription_error: None,
            keyboard_switcher: crate::transcription::keyboard_model_switching::Switcher::new(
                Default::default(),
                None,
            ),
            app_switcher: crate::transcription::app_model_switching::Switcher::new(false, None),
            hud: crate::dictation::indicator::channel().0,
            recognition_start: None,
            listener_failure: Default::default(),
            event_reader: crate::desktop::events::EventReader::open(""),
            activity: Default::default(),
            last_completed_at: None,
            started_at: 0,
        };
        let selection = TranscriptionSelection {
            model: TranscriptionModelId::MaiTranscribe,
            language: "de".into(),
        };
        runtime.handle(super::use_request(selection.clone()));
        assert_eq!(runtime.settings.transcription, selection);
        assert_eq!(runtime.transcription_error, None);
    }
}
