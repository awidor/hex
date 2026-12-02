//! The runtime thread: it applies the window's and the menu bar's requests,
//! saves the transcription language, follows the keyboard layout and app
//! switchers, and publishes what the window and the menu bar show.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::app_settings::AppSettings;
use crate::desktop::activity::{DesktopActivity, last_completed_at};
use crate::desktop::events::{EventReader, VoiceState};
use crate::desktop::host::{
    DesktopListenerSnapshot, DesktopShortcuts, DesktopTranscriptionSnapshot, ListenerStatus,
};
use crate::transcription::models::TranscriptionSelection;

use super::{Published, RUNTIME_TICK, Request, Shared, UPDATER, lock, update_status};

#[allow(clippy::too_many_arguments)]
pub(super) fn run_runtime(
    settings: AppSettings,
    initial_input_source: Option<String>,
    requests: Receiver<Request>,
    shared: &Shared,
    shutdown: &AtomicBool,
    recognition_start: Option<SyncSender<()>>,
    listener_failure: Arc<Mutex<Option<String>>>,
    hud: crate::dictation::indicator::DictationIndicatorSender,
) {
    let mut event_reader = EventReader::open(shared.event_path().to_path_buf());
    let mut activity = DesktopActivity::default();
    activity.refresh(&mut event_reader);
    let last_completed_at = last_completed_at(event_reader.events().iter());
    let mut runtime = Runtime {
        keyboard_switcher: crate::transcription::keyboard_model_switching::Switcher::new(
            settings.keyboard_model_switching.clone(),
            initial_input_source,
        ),
        app_switcher: crate::transcription::app_model_switching::Switcher::new(
            settings.labs.app_model_switching,
            settings
                .labs
                .app_model_switching
                .then(|| crate::transcription::app_model_switching::startup_choice(&settings))
                .flatten(),
        ),
        hud: hud.clone(),
        settings,
        transcription_error: None,
        recognition_start,
        listener_failure,
        event_reader,
        activity,
        last_completed_at,
        started_at: shared.started_at,
    };
    let mut settings_checked = Instant::now();
    loop {
        let mut next = match requests.recv_timeout(RUNTIME_TICK) {
            Ok(request) => Some(request),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        while let Some(request) = next {
            runtime.handle(request);
            next = requests.try_recv().ok();
        }
        if shutdown.load(Ordering::Relaxed) {
            break;
        }
        if settings_checked.elapsed() >= std::time::Duration::from_secs(2) {
            settings_checked = Instant::now();
            runtime.reload_settings();
        }
        runtime.tick();
        runtime.refresh_activity();
        let published = Arc::new(runtime.publish());
        let changed = {
            let mut current = lock(&shared.published);
            let changed = current.as_deref() != Some(&published)
                || current.as_ref().is_some_and(|old| {
                    old.settings.source.revision != published.settings.source.revision
                });
            if changed {
                if current.as_ref().is_none_or(|old| {
                    old.settings.history_retention != published.settings.history_retention
                }) && let Some(history) = super::runtime().and_then(|runtime| runtime.history())
                    && let Err(error) = history.set_retention(published.settings.history_retention)
                {
                    tracing::warn!(%error, "could not apply history retention");
                }
                *current = Some(published);
            }
            changed
        };
        if changed {
            for wake in lock(&shared.wakers).iter() {
                wake();
            }
        }
    }
}

/// Saves `selection` on top of the current `settings.json`, so a change made
/// outside the runtime survives, and returns the settings as saved. The
/// listener's dictation worker follows the saved selection
/// (`recognition::listen`).
#[cfg(not(test))]
fn save_selection(
    _current: &AppSettings,
    selection: TranscriptionSelection,
) -> Result<AppSettings, String> {
    let mut settings = AppSettings::load().map_err(|error| format!("{error:#}"))?;
    if settings.transcription != selection {
        settings
            .save_transcription(selection)
            .map_err(|error| format!("{error:#}"))?;
    }
    Ok(settings)
}

/// Unit tests never read or write this computer's settings.
#[cfg(test)]
fn save_selection(
    current: &AppSettings,
    selection: TranscriptionSelection,
) -> Result<AppSettings, String> {
    let mut settings = current.clone();
    settings.transcription = selection;
    Ok(settings)
}

/// Saves the swap-in selection and the way back together, so a failure
/// leaves both exactly as they were.
#[cfg(not(test))]
fn save_swap(
    _current: &AppSettings,
    plan: &crate::transcription::other_model::Plan,
) -> Result<AppSettings, String> {
    let settings = AppSettings::load().map_err(|error| format!("{error:#}"))?;
    let mut candidate = settings.clone();
    candidate.model_switch_other = Some(plan.other.clone());
    candidate.transcription = plan.to.clone();
    settings
        .update(&candidate)
        .map_err(|error| format!("{error:#}"))
}

/// Unit tests never read or write this computer's settings.
#[cfg(test)]
fn save_swap(
    current: &AppSettings,
    plan: &crate::transcription::other_model::Plan,
) -> Result<AppSettings, String> {
    let mut settings = current.clone();
    settings.model_switch_other = Some(plan.other.clone());
    settings.transcription = plan.to.clone();
    Ok(settings)
}

pub(super) struct Runtime {
    pub(super) settings: AppSettings,
    /// Why the last chosen selection could not be saved, until one is.
    pub(super) transcription_error: Option<String>,
    pub(super) keyboard_switcher: crate::transcription::keyboard_model_switching::Switcher,
    /// Labs › Switch model with app: the foreground application's mode choice.
    pub(super) app_switcher: crate::transcription::app_model_switching::Switcher,
    /// The HUD, for a switch that failed where the person asked for it.
    pub(super) hud: crate::dictation::indicator::DictationIndicatorSender,
    /// Starts the listener once setup is ready; `None` once started.
    pub(super) recognition_start: Option<SyncSender<()>>,
    /// Why the listener stopped, once it has.
    pub(super) listener_failure: Arc<Mutex<Option<String>>>,
    /// The listener's event log, read on this thread so the window can show a
    /// failed dictation without another polling thread.
    pub(super) event_reader: EventReader,
    pub(super) activity: DesktopActivity,
    /// When the current session's newest dictation completed.
    pub(super) last_completed_at: Option<u64>,
    /// When this runtime started, in the event log's wall-clock ms. Failures
    /// older than this belong to the previous session.
    pub(super) started_at: u64,
}

impl Runtime {
    pub(super) fn handle(&mut self, request: Request) {
        match request {
            Request::ChooseModel { model, language } => {
                self.manual_choice();
                let _ = self.apply_transcription(TranscriptionSelection { model, language });
            }
            Request::InputSourceChanged(source) => {
                self.keyboard_switcher
                    .source_changed(source, Instant::now());
            }
            Request::SwapModel => self.swap_model(),
            Request::ReloadSettings => self.reload_settings(),
            Request::Desktop(_)
            | Request::CaptureShortcutFor(_)
            | Request::CancelShortcut
            | Request::SetShortcut { .. } => {}
        }
    }

    fn reload_settings(&mut self) {
        match self.settings.refreshed() {
            Ok(Some(settings)) => {
                self.keyboard_switcher
                    .configure(settings.keyboard_model_switching.clone(), Instant::now());
                self.app_switcher
                    .configure(settings.labs.app_model_switching);
                self.settings = settings;
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "could not reload settings"),
        }
    }

    fn manual_choice(&mut self) {
        self.keyboard_switcher.manual_choice();
        self.app_switcher.manual_choice();
    }

    /// Saves `selection`, which the listener uses from its next dictation.
    /// There is nothing to download or load.
    fn apply_transcription(&mut self, selection: TranscriptionSelection) -> Result<(), String> {
        let saved = crate::transcription::models::validate(&selection)
            .map_err(|error| format!("{error:#}"))
            .and_then(|_| save_selection(&self.settings, selection));
        match saved {
            Ok(settings) => {
                self.settings = settings;
                self.transcription_error = None;
                Ok(())
            }
            Err(error) => {
                tracing::warn!(%error, "could not select the transcription language");
                self.transcription_error = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Labs › Model switch shortcut: swaps the selection with the saved
    /// other one in one write, so a failure leaves both exactly as they
    /// were. A press while a capture records is ignored. There is nothing
    /// to download or load.
    fn swap_model(&mut self) {
        use crate::transcription::other_model;
        if crate::transcription::engine::dictation_busy() {
            tracing::info!("the model switch request was ignored while dictating");
            return;
        }
        let plan = match other_model::planned(&self.settings) {
            Ok(Some(plan)) => plan,
            Ok(None) => return,
            Err(error) => {
                self.report_switch_error(&error);
                return;
            }
        };
        self.manual_choice();
        match save_swap(&self.settings, &plan) {
            Ok(settings) => {
                self.settings = settings;
                self.transcription_error = None;
            }
            Err(error) => {
                tracing::warn!(%error, "could not switch the transcription language");
                self.transcription_error = Some(error.clone());
                if self.settings.labs.failure_notices {
                    self.hud.send(
                        crate::dictation::indicator::DictationIndicatorEvent::Failed {
                            message: Some(crate::desktop::i18n::tr_fill(
                                "Couldn't switch the speech model: {}",
                                &error,
                            )),
                        },
                    );
                }
            }
        }
    }

    /// Shows a failed switch in Settings, and beside the HUD when Labs ›
    /// Failure notices is on.
    fn report_switch_error(&mut self, error: &crate::transcription::other_model::SwitchError) {
        self.transcription_error = Some(error.message());
        if self.settings.labs.failure_notices
            && let Some((template, detail)) = error.notice()
        {
            self.hud.send(
                crate::dictation::indicator::DictationIndicatorEvent::Failed {
                    message: Some(crate::desktop::i18n::tr_fill(template, detail)),
                },
            );
        }
    }

    /// Commits a prepared model and starts a listener that waited for setup.
    fn tick(&mut self) {
        self.tick_at(Instant::now());
    }

    /// Follows the keyboard layout switcher's due choice, if any.
    fn switch_with_keyboard(&mut self, now: Instant) {
        if let Some(choice) = self.keyboard_switcher.take_due_when_idle(now) {
            let selection = TranscriptionSelection {
                model: choice.model,
                language: choice.language,
            };
            if selection == self.settings.transcription {
                // The current selection already is the mapping's.
                self.keyboard_switcher.commit();
            } else {
                match self.apply_transcription(selection) {
                    Ok(()) => self.keyboard_switcher.commit(),
                    Err(_) => self.keyboard_switcher.fail(now),
                }
            }
        }
    }

    /// Feeds one foreground read to the app switcher. Hex's own window and a
    /// moment with no application in front carry no mode, so they leave the
    /// last match and any switch it scheduled alone. A dictation that records
    /// or transcribes, or a meeting that records, holds a due switch until it
    /// finishes.
    pub(super) fn follow_app(
        &mut self,
        observation: crate::transcription::app_model_switching::Observation<'_>,
        now: Instant,
    ) {
        if !self.settings.labs.app_model_switching {
            return;
        }
        self.app_switcher.observe(
            observation,
            |application, bundle_name| {
                crate::transcription::app_model_switching::mode_choice(
                    &self.settings,
                    application,
                    bundle_name,
                )
            },
            now,
        );
        if crate::transcription::app_model_switching::automatic_switch_held() {
            return;
        }
        let Some(choice) = self
            .app_switcher
            .take_due(now, &self.settings.transcription)
        else {
            return;
        };
        match self.apply_transcription(TranscriptionSelection {
            model: choice.model,
            language: choice.language,
        }) {
            Ok(()) => self.app_switcher.commit(),
            Err(_) => self.app_switcher.fail(now),
        }
    }

    /// Reads the listener's newest events, bounded by `EventReader`'s
    /// retention, so the window's warning follows failed dictations.
    fn refresh_activity(&mut self) {
        self.activity.refresh(&mut self.event_reader);
        self.last_completed_at = last_completed_at(self.event_reader.events().iter());
    }

    pub(super) fn tick_at(&mut self, now: Instant) {
        if crate::transcription::other_model::take_request() {
            self.swap_model();
        }
        self.switch_with_keyboard(now);
        // Read the frontmost application only while the lab is on. Hex's own
        // window names no mode and is ignored.
        let (application, bundle_name) = self
            .settings
            .labs
            .app_model_switching
            .then(crate::dictation::context::frontmost_other_application)
            .flatten()
            .unzip();
        self.follow_app(
            crate::transcription::app_model_switching::Observation::frontmost(
                application.as_deref(),
                bundle_name.flatten().as_deref(),
            ),
            now,
        );
        if self.recognition_start.is_some()
            && crate::desktop::onboarding::launch_ready(&self.settings.transcription)
            && let Some(start) = self.recognition_start.take()
        {
            let _ = start.try_send(());
        }
    }

    fn publish(&self) -> Published {
        let failure = lock(&self.listener_failure).clone();
        let running = self.recognition_start.is_none() && failure.is_none();
        Published {
            listener: DesktopListenerSnapshot {
                running,
                warming: false,
                status: if failure.is_some() {
                    ListenerStatus::Stopped
                } else if running {
                    ListenerStatus::Enabled
                } else if !crate::transcription::models::is_ready() {
                    ListenerStatus::ApiKeyRequired
                } else {
                    ListenerStatus::WaitingForSetup
                },
                warning: failure,
                notice: None,
                last_failure: self
                    .activity
                    .visible_failure_since(self.started_at, self.last_completed_at),
                shortcuts: DesktopShortcuts::Registered,
                shortcuts_configurable: false,
            },
            transcription: DesktopTranscriptionSnapshot {
                error: self.transcription_error.clone(),
                selection: self.settings.transcription.clone(),
            },
            update_status: update_status(),
            update_notes: UPDATER.get().and_then(crate::updater::Updater::notes),
            settings: self.settings.clone(),
            dictating: crate::labs::dictation_menu()
                && matches!(self.activity.state, Some(VoiceState::Dictating)),
        }
    }
}
