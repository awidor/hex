//! The window's per-frame event plumbing: service adoption, pane polling,
//! and pane-leaving, moved out of `rune_ui.rs` for size.

use super::*;

/// Linux and Windows: the listing and a chosen transcript folder, from the
/// meetings the window keeps itself.
#[cfg(not(target_os = "macos"))]
fn local_meetings(ui: &mut Ui) -> bool {
    let mut changed = false;
    if ui.pane == Pane::Meetings
        && meetings::available(ui)
        && let Some(listed) = ui.meetings.local.meetings()
    {
        ui.meetings.adopt(listed);
        changed = true;
    }
    match ui.meetings.local.chosen_folder() {
        Some(Ok(folder)) => {
            ui.platform.meeting_folder_error = None;
            ui.update(|settings| settings.meetings.output_folder = Some(folder));
            changed = true;
        }
        Some(Err(error)) => {
            ui.platform.meeting_folder_error = Some(error);
            changed = true;
        }
        None => {}
    }
    changed
}

/// Runs before every frame: adopts service updates, follows shortcut
/// capture, model preparation, the OpenCode catalog, history, and setup, and
/// saves paused text edits. True when anything shown changed.
pub(super) fn poll(ui: &mut Ui, clock: f64, tx: &mut Tx) -> bool {
    if clock >= ui.tick_at && ui.window.as_ref().is_some_and(rune::AppHandle::is_visible) {
        ui.tick_at = clock + WINDOW_TICK.as_secs_f64();
        tx.wake_after(WINDOW_TICK);
    }
    let now = Instant::now();
    let mut changed = ui.save_drafts(now);
    changed |= paste_access::poll(ui);
    // The OpenCode catalog is read only while a pane that uses it shows:
    // Modes, or Meetings › Settings while OpenCode writes the summaries.
    changed |= ui.models.poll(
        ui.live()
            && (ui.pane == Pane::Modes || platform_settings::summary_model_shown(ui))
            && ui.window.as_ref().is_some_and(rune::AppHandle::is_visible),
    );
    changed |= history::poll(ui);
    #[cfg(hex_capture)]
    let mut changed = scrawl::poll_list(ui) | changed;
    #[cfg(all(target_os = "macos", hex_capture))]
    {
        changed |= history::unified::poll(ui);
    }
    if ui.pane == Pane::Output && !ui.labs_open {
        changed |= output::poll(ui, clock, tx);
    }
    // Mode rows show their applications' icons, which the catalog locates.
    if matches!(ui.pane, Pane::Modes | Pane::Output)
        && ui
            .settings
            .dictation_processing
            .modes
            .iter()
            .any(|mode| !mode.applications.is_empty())
    {
        ui.modes.ensure_applications();
    }
    changed |= ui.modes.poll(ui.live());
    changed |= modes::poll_chooser(ui);
    changed |= meetings::poll_import(ui);
    changed |= meetings::poll_embedding(ui);
    changed |= meetings::poll_subtitles(ui);
    // General and the first run show the key, so they follow one set or
    // removed outside the window.
    let key_shown = (ui.first_run.is_some() || (ui.pane == Pane::General && !ui.labs_open))
        && ui.window.as_ref().is_some_and(rune::AppHandle::is_visible);
    changed |= api_key::poll(ui, clock, key_shown);
    changed |= meetings::audio_source::poll(ui, clock);
    changed |= vocabulary::poll(ui);
    // Labs › Screenshots' folder chooser, on macOS.
    #[cfg(all(target_os = "macos", hex_capture))]
    {
        changed |= labs::screenshots::poll(ui);
    }
    changed |= drop_transcribe::poll(ui);
    let login_unknown = ui.platform.login_item.is_none();
    changed |= settings::poll_microphones(ui);
    // General names the input in use; list again when the OS reports an
    // input change. Windows' endpoint watcher reports default changes; the
    // periodic refresh stays as a fallback.
    if ui.pane == Pane::General
        && ui.live()
        && ui.window.as_ref().is_some_and(rune::AppHandle::is_visible)
        && (ui.microphones_route != Some(crate::audio::input_route_generation())
            || (cfg!(target_os = "windows") && clock >= ui.microphones_listed_at + 3.0))
    {
        settings::refresh_microphones(ui);
        ui.microphones_listed_at = clock;
    }
    platform_settings::update_shown_permissions(ui);
    changed |= ui.host.poll(&mut ui.platform);
    #[cfg(not(target_os = "macos"))]
    {
        changed |= settings::poll_input_sources(ui, clock);
    }
    // macOS reports the login item moments after launch; its switch replaces
    // "Checking…" at once instead of fading in and reflowing the row.
    if login_unknown && ui.platform.login_item.is_some() {
        tx.instant();
    }
    if ui.pane == Pane::Meetings
        && meetings::available(ui)
        && let Some(listed) = ui.host.meetings()
    {
        ui.meetings.adopt(listed);
        changed = true;
    }
    #[cfg(not(target_os = "macos"))]
    if matches!(ui.host, platform::PlatformHost::Local(_)) {
        changed |= local_meetings(ui);
    }
    changed |= ui
        .activity
        .poll(ui.platform.activity_log.as_ref(), ui.pane == Pane::Activity);
    if let Service::Live(backend) = &mut ui.service {
        backend.refresh();
        let error = backend.error();
        let (view, settings) = match backend.state() {
            Some(state) => (Some(state.view), Some(state.settings)),
            None => (None, None),
        };
        if error != ui.connection_error {
            ui.connection_error = error;
            changed = true;
        }
        if view != ui.view {
            ui.view = view;
            changed = true;
        }
        if let Some(settings) = settings {
            changed |= ui.adopt(settings);
            changed |= leave_hidden_pane(ui);
        }
    }
    // The lab, the selected meeting's status, or its notes can take the
    // selection away between frames.
    changed |= meetings::settle_selection(ui);
    changed |= onboarding::poll(ui);
    changed |= onboarding_kit::live::poll(ui, tx);
    changed |= general::poll_level(ui, clock, tx);
    let visible = ui.window.as_ref().is_none_or(rune::AppHandle::is_visible);
    changed |= explainer::poll(ui, clock, visible, tx);
    changed |= sound_sets::poll(ui, clock, tx);
    changed |= calls::poll(ui, clock, visible);
    #[cfg(hex_capture)]
    {
        changed |= scrawl::routing_rules::poll(ui, clock, visible);
    }
    changed | settings::advance_capture(ui, clock, tx)
}

/// Adopted settings may hide the pane on screen: the Hex Microphone turned off
/// from `hex settings` hides Voice Filter, and Labs › Modes editor turned off
/// while the editor shows hides Modes. The window leaves, Output standing in
/// for the editor it replaced. Returns whether the pane moved.
pub(super) fn leave_hidden_pane(ui: &mut Ui) -> bool {
    if ui.pane.shown(ui) {
        return false;
    }
    ui.pane = match ui.pane {
        Pane::Modes => Pane::Output,
        _ => Pane::General,
    };
    ui.close_modal();
    ui.open = None;
    true
}
