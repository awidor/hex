//! Onboarding story state and progression used by the live first-run tour
//! and its headless scenes/motion-gate tests.
//!
//! Hex transcribes with MAI-Transcribe on Azure, so the first run opens on the API key
//! step, never on a model download: there is nothing to download, pick, or
//! prepare. The comedy, the permissions, and the practice game play as the
//! person walks them; the practice needs a key, so one skipped passes over
//! it.

mod beat;
#[cfg(test)]
mod motion_gate;
mod replay;

pub(crate) use beat::{
    Beat, DemoBeat, DemoPhase, PermissionKind, PracticeBeat, PracticePhase, TypingRun,
};
pub(super) use replay::strip;

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(test)]
use rune::{Cx, El};
use rune::{TextEdit, Tx};

#[cfg(test)]
use super::super::controls::Paint;
use super::dictated::Dictated;
use super::fixture::{ANSWER_TRY, Take};
#[cfg(test)]
use super::flows;
use super::hex_meter::BUILD_SECS;
use super::hud_stage::LiveHud;
use super::live::Live;
use super::scene_script::Script;
use super::sfx::SfxTrack;
use super::{permissions, typing, versus};
use crate::desktop::onboarding::Practice;

static LIVE_WINDOW: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_live_window(live: bool) {
    LIVE_WINDOW.store(live, Ordering::Relaxed);
}

pub(crate) fn is_live_window() -> bool {
    LIVE_WINDOW.load(Ordering::Relaxed)
}

/// How long a story shows the key step before it goes on as if a key had
/// been pasted. The real first run waits for the person.
const KEY_HOLD: f64 = 1.6;
const PERMISSIONS_WAIT: f64 = 0.6;
// Ask for the next display frame, including 120 Hz displays. Rune paces a
// hidden or unpaced window itself rather than spinning on a zero deadline.
pub(super) const FRAME: Duration = Duration::ZERO;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flow {
    #[cfg_attr(not(test), allow(dead_code))]
    Versus,
    FirstRun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Step {
    /// The first run's key step: Hex asks for the Azure endpoint and API key.
    /// `"Without Hex · With Hex"` has no key to ask for and shows its intro.
    Key,
    Parked,
    YourTurn,
    Hearing,
    Heard,
    Done,
    Microphone,
    Try,
    TryHearing,
    TryHeard,
    Accessibility,
    Ready,
}

impl Step {
    /// The demo and the practice: the pages setup doesn't need, which Skip
    /// passes over.
    pub(crate) fn optional(self) -> bool {
        matches!(
            self,
            Self::Parked
                | Self::YourTurn
                | Self::Hearing
                | Self::Heard
                | Self::Done
                | Self::Try
                | Self::TryHearing
                | Self::TryHeard
        )
    }
}

pub(crate) struct Onboard {
    pub(crate) flow: Flow,
    /// The Azure endpoint and API key are set, so Hex can transcribe: the key step is
    /// passed, and the practice can hear.
    pub(crate) has_key: bool,
    /// A key was set when this run began, so its key step never showed.
    pub(crate) had_key: bool,
    /// A run resumed part-way: its key step goes on to what setup still
    /// needs, not to the comedy again.
    pub(crate) resumed: bool,
    /// Words show while the shortcut is held (the live session), not
    /// only once it lifts.
    pub(crate) streams: bool,
    pub(crate) caps: Vec<String>,
    shortcut_index: usize,
    /// The active beat and its per-beat clocks and flags.
    pub(crate) beat: Beat,
    pub(crate) now: f64,
    pub(crate) reduced: Cell<bool>,
    pub(crate) motion: super::landing::Motion,
    /// When the story last polled.
    polled: f64,
    /// Every pause and the key pace of `"Without Hex"`, tunable live.
    pub(crate) timing: typing::Timing,
    /// `"Without Hex"` as [`Self::timing`] times it.
    pub(crate) scene: typing::Scene,
    pub(crate) partial: &'static str,
    pub(crate) take: &'static Take,
    pub(crate) meter: (f32, f32),
    pub(crate) granted: bool,
    /// The microphone is on.
    pub(crate) mic_granted: bool,
    /// The practice game has started this run.
    played: bool,
    pub(crate) scripted_try: bool,
    manual_override: bool,
    pub(crate) auto_due_at: Option<f64>,
    pub(crate) practice: TextEdit,
    /// The `"Your turn"` plate, on the microphone's real level.
    pub(crate) hud: LiveHud,
    pub(crate) sfx: SfxTrack,
    /// Set when this is Hex's real first run (Labs):
    /// what the window's tour reports, in place of the fixtures.
    pub(crate) live: Option<Live>,
    /// `"Hex is ready"`'s Launch at login ask.
    pub(crate) login: super::login::LoginAsk,
    /// The dictated words flying into the practice field.
    pub(crate) dictated: Dictated,
    /// A story's stand-in for a real dictation on the interactive try.
    pub(crate) rehearsal: Option<Rehearsal>,
    /// The interactive try as the plain practice field, not the game.
    pub(crate) practice_field: bool,
    /// Presses too short to dictate on the practice, for its coaching.
    pub(crate) taps: u8,
    /// The shortcut starts and stops dictation instead of being held.
    pub(crate) toggle: bool,
    /// A story that plays the whole first run by itself: it presses
    /// the Launch Room's row, and its scripted player ends the game.
    pub(crate) autoplay: bool,
    /// Where Hex lives once onboarding closes, under `"Hex is ready"`.
    pub(crate) home: super::landing::Home,
}

/// A story's dictation of [`ANSWER_TRY`] on the interactive `"Your turn"`,
/// through the same live words and paste as Hex's real one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rehearsal {
    /// Whether the live session sends words while the shortcut is held.
    pub(crate) streams: bool,
    from: f64,
    pasted: bool,
}

impl Rehearsal {
    /// How long after `"Your turn"` shows the shortcut goes down.
    const LEAD: f64 = 1.0;
    /// How long the paste takes after the shortcut comes up.
    const TRANSCRIBE: f64 = 0.45;

    pub(crate) fn new(streams: bool) -> Self {
        Self {
            streams,
            from: f64::INFINITY,
            pasted: false,
        }
    }

    fn elapsed(&self, now: f64) -> f64 {
        now - self.from - Self::LEAD
    }

    fn held(&self, now: f64) -> bool {
        let t = self.elapsed(now);
        (0.0..ANSWER_TRY.release).contains(&t)
    }

    fn partial(&self, now: f64) -> Option<crate::transcription::engine::Partial> {
        (self.streams && self.held(now)).then(|| crate::transcription::engine::Partial {
            stable: ANSWER_TRY.partial(self.elapsed(now)).to_owned(),
            tentative: String::new(),
        })
    }

    fn paste_due(&mut self, now: f64) -> bool {
        let due = !self.pasted && self.elapsed(now) >= ANSWER_TRY.release + Self::TRANSCRIBE;
        self.pasted |= due;
        due
    }
}

impl Drop for Onboard {
    fn drop(&mut self) {
        self.sfx.flush_offline_if_requested(self.now.max(1.0));
    }
}

const PRESET_SHORTCUTS: &[&[&str]] = &[&["⌥"], &["fn"], &["⌃", "Space"], &["R⌘"]];

impl Onboard {
    pub(super) fn new(flow: Flow) -> Self {
        let timing = if flow == Flow::FirstRun {
            typing::Timing::first_run()
        } else {
            typing::Timing::default()
        };
        Self {
            flow,
            // The comedy alone has no key to ask for.
            has_key: flow == Flow::Versus,
            had_key: false,
            resumed: false,
            streams: true,
            caps: crate::app_settings::AppSettings::default()
                .dictation_hotkey
                .keycaps(),
            shortcut_index: 0,
            beat: Beat::Key,
            now: 0.0,
            reduced: Cell::new(false),
            motion: super::landing::Motion::default(),
            polled: f64::NEG_INFINITY,
            scene: typing::Scene::build(&timing),
            timing,
            partial: "",
            take: Script::chosen().take(),
            meter: (0.0, 0.0),
            granted: false,
            mic_granted: false,
            played: false,
            scripted_try: false,
            manual_override: false,
            auto_due_at: None,
            practice: TextEdit::default(),
            hud: LiveHud::default(),
            sfx: SfxTrack::default(),
            live: None,
            login: super::login::LoginAsk::default(),
            dictated: Dictated::default(),
            rehearsal: None,
            practice_field: false,
            taps: 0,
            toggle: false,
            autoplay: false,
            home: super::landing::Home::MenuBar,
        }
    }

    /// True when `"Your turn"` should wait for real voice dictation / typing
    /// rather than auto-playing the scripted reply.
    pub(crate) fn interactive_try(&self) -> bool {
        self.flow == Flow::FirstRun
            && (self.live.is_some() || is_live_window() || self.rehearsal.is_some())
            && !self.scripted_try
    }

    /// Cycles the shortcut capsule on `"Your turn"` so clicking it previews
    /// changing the dictation key.
    pub(crate) fn cycle_shortcut(&mut self) {
        self.shortcut_index = (self.shortcut_index + 1) % PRESET_SHORTCUTS.len();
        self.caps = PRESET_SHORTCUTS[self.shortcut_index]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        self.sfx.on_capsule_tap();
    }

    /// Called when the interactive `"Your turn"` [`TextArea`] changes (e.g. a
    /// real dictation paste from Hex lands or the user types).
    pub(crate) fn on_practice_change(&mut self, _: &mut Tx) {
        if super::game::changed(self) {
            return;
        }
        self.dictated.changed(&self.practice.text, self.now);
        let has_words = !self.practice.text.trim().is_empty();
        let mut landed = false;
        if let Some(practice) = self.beat.practice_mut() {
            practice.hud_landed |= has_words;
            if has_words && matches!(practice.phase, PracticePhase::Try) {
                practice.phase = PracticePhase::Heard { take_from: None };
                landed = true;
            } else if !has_words && matches!(practice.phase, PracticePhase::Heard { .. }) {
                practice.phase = PracticePhase::Try;
            }
        }
        if landed {
            self.sfx.on_live_dictation_landed(self.now);
        }
    }

    /// Clicking `Continue →` immediately advances to the next step.
    pub(crate) fn press_continue(&mut self) {
        self.manual_override = true;
        self.auto_due_at = None;
        self.sfx.on_capsule_tap();
        match self.step() {
            // The permission steps move on as the story does, so what setup
            // still needs decides the next page.
            Step::Microphone | Step::Accessibility => {
                self.auto_due_at = Some(self.now);
            }
            Step::Done => self.jump_to_ready(),
            Step::TryHeard => self.after_game(),
            _ => {}
        }
    }

    /// Skip on the demo or the practice: on to the next step setup still
    /// needs (the permissions), else Hex is ready.
    pub(crate) fn skip_optional(&mut self) {
        if !self.step().optional() {
            return;
        }
        if self.granted {
            self.jump_to_ready();
        } else {
            self.resume_setup();
        }
    }

    /// Leaving the practice: Accessibility, if it's still to ask for, then
    /// `"Hex is ready"`.
    pub(crate) fn after_game(&mut self) {
        if self.granted {
            self.jump_to_ready();
        } else {
            self.jump_to_accessibility();
        }
    }

    /// Leaves the practice as Continue would, but keeps the soundtrack so
    /// far, for a story that plays itself.
    pub(super) fn leave_game_keeping_sound(&mut self, now: f64) {
        self.manual_override = true;
        self.auto_due_at = if self.granted {
            self.jump_to_ready();
            None
        } else {
            to_accessibility(self, now).map(|secs| now + secs)
        };
    }

    /// The real first run's next beat is due now.
    pub(crate) fn move_on(&mut self) {
        self.manual_override = true;
        self.auto_due_at = Some(self.now);
    }

    /// The key step, as a new install opens on it.
    pub(crate) fn jump_to_key(&mut self) {
        self.manual_override = true;
        self.sfx.clear();
        self.practice.focused = false;
        self.beat = Beat::Key;
        self.sfx.on_key_step(self.now);
        // A story shows the step a beat; the real first run waits on it.
        self.auto_due_at = Some(if self.live.is_some() {
            self.now
        } else {
            self.has_key = false;
            self.now + KEY_HOLD
        });
    }

    pub(crate) fn jump_to_demo(&mut self) {
        self.manual_override = true;
        self.sfx.clear();
        self.practice.focused = false;
        self.partial = "";
        self.auto_due_at = None;
        park(self, self.now);
    }

    /// `Skip →` or Escape: leaves the comedy for whatever follows it. True
    /// when there was one to skip.
    pub(crate) fn skip_scene(&mut self) -> bool {
        if !versus::skippable(self) {
            return false;
        }
        self.manual_override = true;
        self.sfx.clear();
        self.sfx.on_capsule_tap();
        let now = self.now;
        self.auto_due_at = if self.flow == Flow::FirstRun {
            leave_comedy(self, now)
        } else {
            if let Some(demo) = self.beat.demo_mut() {
                demo.enter_done();
            }
            next_beat(self, now)
        }
        .map(|secs| now + secs);
        true
    }

    pub(crate) fn start_scene(&mut self) {
        let Some(demo) = self.beat.demo_mut() else {
            return;
        };
        if !matches!(demo.phase, DemoPhase::Parked) || demo.typing.is_some() {
            return;
        }
        // The conversation opens on Jay finishing his question; the scene's
        // clock starts once it lands.
        let from = self.now + self.timing.opening;
        demo.typing = Some(TypingRun {
            from,
            in_place: false,
        });
        self.manual_override = true;
        self.sfx.on_opened(self.now);
        self.sfx.on_without_hex(from, &self.scene);
        self.auto_due_at = Some(from + self.scene.duration());
    }

    /// `"Without Hex"` with the conversation already open: Jay's messages
    /// land in it one by one, each with its sound, and the scene's clock
    /// starts after them. The first run opens this way.
    pub(crate) fn open_scene(&mut self) {
        let from = self.now + self.scene.lead_in();
        let Some(demo) = self.beat.demo_mut() else {
            return;
        };
        if !matches!(demo.phase, DemoPhase::Parked) || demo.typing.is_some() {
            return;
        }
        demo.typing = Some(TypingRun {
            from,
            in_place: true,
        });
        self.sfx.on_arrivals(from, &self.scene);
        self.sfx.on_without_hex(from, &self.scene);
        self.auto_due_at = Some(from + self.scene.duration());
    }

    /// Rebuilds [`Self::scene`] after a change to [`Self::timing`].
    #[cfg(test)]
    fn retime(&mut self) {
        self.scene = typing::Scene::build(&self.timing);
        if let Some(demo) = self.beat.demo_mut()
            && matches!(demo.phase, DemoPhase::Parked)
            && demo.typing.is_some()
        {
            // A scene already playing starts over, waiting for the button.
            demo.typing = None;
            demo.sent_seen = 0;
            self.auto_due_at = None;
            self.sfx.clear();
        }
    }

    pub(crate) fn jump_to_microphone(&mut self) {
        self.leave_for_permission();
        let now = self.now;
        self.auto_due_at = to_microphone(self, now).map(|secs| now + secs);
    }

    pub(crate) fn jump_to_accessibility(&mut self) {
        self.leave_for_permission();
        let now = self.now;
        self.auto_due_at = to_accessibility(self, now).map(|secs| now + secs);
    }

    fn leave_for_permission(&mut self) {
        self.manual_override = true;
        self.sfx.clear();
        self.practice.focused = false;
    }

    /// A real first run resumed at setup: the first permission it still
    /// asks for, else (Linux and Windows ask for none) on to the practice.
    pub(super) fn resume_setup(&mut self) {
        if !self.mic_granted {
            self.jump_to_microphone();
        } else if !self.granted {
            self.jump_to_accessibility();
        } else {
            self.leave_for_permission();
            let now = self.now;
            self.auto_due_at = to_practice(self, now).map(|secs| now + secs);
        }
    }

    pub(crate) fn jump_to_try(&mut self) {
        self.manual_override = true;
        self.auto_due_at = None;
        self.sfx.clear();
        self.partial = "";
        self.practice = TextEdit::default();
        self.practice.focused = self.interactive_try();
        self.dictated.reset();
        self.played = true;
        if let Some(rehearsal) = self.rehearsal.as_mut() {
            *rehearsal = Rehearsal::new(rehearsal.streams);
            rehearsal.from = self.now;
        }
        self.beat = Beat::Practice(Box::new(PracticeBeat::new(self.now)));
        if !self.interactive_try() {
            self.auto_due_at = Some(self.now + 1.2);
        }
    }

    /// The real first run sets these as the story would at its start.
    pub(super) fn begin_live(&mut self, now: f64) {
        self.manual_override = true;
        self.auto_due_at = begin_first_run(self, now).map(|secs| now + secs);
    }

    pub(crate) fn jump_to_ready(&mut self) {
        self.manual_override = true;
        self.auto_due_at = None;
        self.practice.focused = false;
        self.beat = Beat::Ready { from: self.now };
        self.sfx.on_ready(self.now, self.reduced.get());
    }

    /// Seconds since `"Hex is ready"` appeared; a scene opened on it shows
    /// it settled.
    pub(crate) fn ready_age(&self) -> f64 {
        self.beat
            .ready_from()
            .map_or(f64::INFINITY, |from| self.now - from)
    }

    pub(crate) fn listening_peak(&self) -> Option<f32> {
        if self.live_hold_from().is_some() {
            return Some(crate::audio::input_level::recent().unwrap_or(0.0));
        }
        matches!(self.step(), Step::Hearing | Step::TryHearing).then_some(self.meter.1)
    }

    /// Hex can transcribe: an API key is set.
    pub(crate) fn can_hear(&self) -> bool {
        self.has_key
    }

    pub(crate) fn streams(&self) -> bool {
        self.streams
    }
}

#[cfg(test)]
fn view(s: &Onboard, cx: &mut Cx<Onboard>) -> El {
    let p = Paint::new(cx.system_dark(), cx.env().scale);
    s.reduced.set(cx.is_reduced_motion());
    flows::view(p, s)
}

/// `"Without Hex"`, waiting for the Launch Room's row.
fn park(s: &mut Onboard, now: f64) {
    s.beat = Beat::Demo(DemoBeat::parked(now));
    s.sfx.on_parked(now);
}

/// Starts the first run at `now`: on the key step, or past it with a key
/// already set. The story's next beat is due after the returned seconds.
pub(super) fn begin_first_run(s: &mut Onboard, now: f64) -> Option<f64> {
    s.now = now;
    s.resumed = false;
    s.had_key = s.has_key;
    if s.has_key {
        park(s, now);
        return Some(0.0);
    }
    s.beat = Beat::Key;
    s.sfx.on_key_step(now);
    // A story shows the step a beat; the real first run waits on it.
    Some(if s.live.is_some() { 0.0 } else { KEY_HOLD })
}

/// Moves the story one beat on at `now`; the next is due after the returned
/// seconds, or waits for the user.
fn next_beat(s: &mut Onboard, now: f64) -> Option<f64> {
    if s.flow == Flow::FirstRun {
        return first_run_next(s, now);
    }
    match s.step() {
        // The comedy's intro, then the Launch Room's row to press.
        Step::Key => {
            park(s, now);
            None
        }
        Step::Parked if s.beat.demo().is_none_or(|d| d.typing.is_none()) => None,
        Step::Parked => {
            if let Some(demo) = s.beat.demo_mut() {
                demo.enter_your_turn(now);
            }
            s.sfx.on_rewind(now);
            Some(versus::BEFORE_KEY)
        }
        Step::YourTurn => {
            hear(s, now);
            Some(Script::chosen().take().release + 0.1)
        }
        Step::Hearing => {
            if let Some(demo) = s.beat.demo_mut() {
                demo.enter_heard();
            }
            Some(versus::reply_secs(s))
        }
        Step::Heard => {
            if let Some(demo) = s.beat.demo_mut() {
                demo.enter_done();
            }
            s.sfx.on_score(now);
            Some(SCORE_HOLD)
        }
        Step::Done => {
            s.beat = Beat::Ready { from: now };
            s.sfx.on_ready(now, s.reduced.get());
            None
        }
        _ => None,
    }
}

/// How long the score holds before the story moves on, when nobody is
/// there to press `Continue →`.
const SCORE_HOLD: f64 = 4.5;

/// `"With Hex"`: the shortcut goes down and Jay's answer is spoken.
fn hear(s: &mut Onboard, now: f64) {
    s.take = Script::chosen().take();
    if let Some(demo) = s.beat.demo_mut() {
        demo.enter_hearing(now);
    }
    s.sfx.on_voice_take(now, s.take);
    s.sfx.on_words(
        versus::launches(s.streams()).into_iter().map(|at| now + at),
        &mut super::sfx::WordHits::default(),
    );
    let beats = versus::hex_beats(s.streams(), &s.timing);
    s.sfx.on_hex_reply(now, &beats);
}

/// The first run: the API key, `"Without Hex"` and a scripted `"With Hex"`,
/// then the microphone, the practice game as the user's own `"With Hex"`
/// when a key is set, Accessibility, and `"Hex is ready"`.
pub(super) fn first_run_next(s: &mut Onboard, now: f64) -> Option<f64> {
    const WAIT: f64 = 0.25;
    match s.step() {
        // The real permissions wait for macOS, then hold their checks a beat.
        Step::Microphone
            if s.live
                .as_ref()
                .is_some_and(|live| !live.mic_granted_for(now)) =>
        {
            Some(WAIT)
        }
        Step::Accessibility if s.live.as_ref().is_some_and(|live| !live.granted_for(now)) => {
            Some(WAIT)
        }
        // The real first run holds the key step until a key is set or the
        // person skips it.
        Step::Key
            if s.live
                .as_ref()
                .is_some_and(|live| !s.has_key && !live.key.skipped) =>
        {
            Some(WAIT)
        }
        Step::Key => {
            // A story goes on as if a key had been pasted.
            if s.live.is_none() {
                s.has_key = true;
            }
            if s.has_key {
                s.sfx.on_key_set(now);
            }
            if s.resumed {
                return leave_comedy(s, now);
            }
            park(s, now);
            first_run_next(s, now)
        }
        // The conversation is there as the key step passes.
        Step::Parked if s.beat.demo().is_none_or(|d| d.typing.is_none()) => {
            s.open_scene();
            Some(s.scene.lead_in() + s.scene.duration() + COMEDY_HOLD)
        }
        // `"Without Hex"` plays out and its last line holds a beat; then
        // `"With Hex"` shows how it goes, with nothing asked of the user
        // yet.
        Step::Parked => {
            let from = s.beat.demo()?.typing_from()?;
            let left = from + s.scene.duration() + COMEDY_HOLD - now;
            if left > 1e-3 {
                return Some(left);
            }
            if let Some(demo) = s.beat.demo_mut() {
                demo.enter_your_turn(now);
            }
            s.sfx.on_rewind(now);
            Some(versus::BEFORE_KEY)
        }
        Step::YourTurn => {
            hear(s, now);
            Some(Script::chosen().take().release + 0.1)
        }
        Step::Hearing => {
            if let Some(demo) = s.beat.demo_mut() {
                demo.enter_heard();
            }
            Some(versus::reply_secs(s))
        }
        // The happy ending holds a beat before the permissions come in.
        Step::Heard => {
            let done = s
                .beat
                .demo()
                .and_then(DemoBeat::take_from)
                .map_or(now, |from| from + versus::hex_done_secs(s));
            let left = done + ENDING_HOLD - now;
            if left > 1e-3 {
                return Some(left);
            }
            leave_comedy(s, now)
        }
        Step::Microphone => to_practice(s, now),
        Step::Try => {
            if s.interactive_try() {
                return None;
            }
            if let Some(practice) = s.beat.practice_mut() {
                practice.phase = PracticePhase::Hearing { take_from: now };
            }
            s.take = &ANSWER_TRY;
            s.sfx.on_voice_take(now, &ANSWER_TRY);
            Some(ANSWER_TRY.release + 0.1)
        }
        Step::TryHearing => {
            if let Some(practice) = s.beat.practice_mut()
                && let PracticePhase::Hearing { take_from } = practice.phase
            {
                practice.phase = PracticePhase::Heard {
                    take_from: Some(take_from),
                };
            }
            Some(2.2)
        }
        Step::TryHeard => {
            if s.interactive_try() {
                return None;
            }
            if s.granted {
                s.jump_to_ready();
                None
            } else {
                to_accessibility(s, now)
            }
        }
        // A real first run that had to ask before the practice plays it now.
        Step::Accessibility if !s.played => to_practice(s, now),
        Step::Accessibility => {
            s.jump_to_ready();
            None
        }
        // The first run has no score: `"With Hex"` goes on to the microphone.
        Step::Done | Step::Ready => None,
    }
}

/// Short presses on the practice before it offers tap to start instead.
pub(crate) const TAPS_BEFORE_TOGGLE: u8 = 2;

/// How long `"Without Hex"`'s last line holds before the first run moves on,
/// after the scene's own hold on the removal ([`typing::Timing::fired`]).
const COMEDY_HOLD: f64 = 0.8;
/// How long `"With Hex"`'s happy ending stays before the first run moves on.
const ENDING_HOLD: f64 = 1.5;

/// Out of the comedy, by `"With Hex"`'s end or `Skip →`.
fn leave_comedy(s: &mut Onboard, now: f64) -> Option<f64> {
    if s.mic_granted || s.granted {
        to_practice(s, now)
    } else {
        to_microphone(s, now)
    }
}

fn to_microphone(s: &mut Onboard, now: f64) -> Option<f64> {
    s.practice.focused = false;
    s.beat = Beat::Permission {
        kind: PermissionKind::Microphone,
        from: now,
    };
    if s.live.is_some() {
        return Some(PERMISSIONS_WAIT);
    }
    s.sfx.on_microphone(now);
    Some(permissions::MIC_SECS)
}

fn to_accessibility(s: &mut Onboard, now: f64) -> Option<f64> {
    s.practice.focused = false;
    s.beat = Beat::Permission {
        kind: PermissionKind::Accessibility,
        from: now,
    };
    if s.live.is_some() {
        return Some(PERMISSIONS_WAIT);
    }
    s.sfx.on_accessibility(now);
    Some(permissions::AX_SECS)
}

/// On to the practice game as `"With Hex"`. Hex's shortcut works only with
/// Accessibility, so a real first run without it asks for it first. Without
/// an API key Hex can't hear the practice: `"Hex is ready"` says so.
fn to_practice(s: &mut Onboard, now: f64) -> Option<f64> {
    if s.live.is_some() && !s.granted {
        return to_accessibility(s, now);
    }
    if !s.can_hear() {
        s.jump_to_ready();
        return None;
    }
    s.beat = Beat::Practice(Box::new(PracticeBeat::new(now)));
    s.played = true;
    s.partial = "";
    s.practice = TextEdit::default();
    s.dictated.reset();
    if let Some(rehearsal) = s.rehearsal.as_mut() {
        *rehearsal = Rehearsal::new(rehearsal.streams);
        rehearsal.from = now;
    }
    if s.interactive_try() {
        s.practice.focused = true;
        None
    } else {
        Some(1.2)
    }
}

#[cfg(target_os = "macos")]
pub(super) fn physical_shortcut_held(caps: &[String]) -> bool {
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state_id: u32) -> u64;
    }
    const HID_SYSTEM_STATE: u32 = 1;
    if caps.is_empty() {
        return false;
    }
    let flags = unsafe { CGEventSourceFlagsState(HID_SYSTEM_STATE) };
    caps.iter().all(|cap| {
        if cap.contains('⌥') || cap.contains("Alt") {
            (flags & 0x0008_0000) != 0
        } else if cap.contains('⌘') {
            (flags & 0x0010_0000) != 0
        } else if cap.contains('⌃') || cap.contains("Ctrl") {
            (flags & 0x0004_0000) != 0
        } else if cap.contains('⇧') || cap.contains("Shift") {
            (flags & 0x0002_0000) != 0
        } else if cap == "fn" {
            (flags & 0x0080_0000) != 0
        } else {
            false
        }
    })
}

#[cfg(not(target_os = "macos"))]
pub(super) fn physical_shortcut_held(_: &[String]) -> bool {
    false
}

#[cfg(test)]
fn poll(s: &mut Onboard, now: f64, tx: &mut Tx) -> bool {
    if advance_to(s, now, tx) {
        tx.wake_after(FRAME);
    }
    true
}

/// Moves the story to `now`; true while anything on it still moves.
pub(super) fn advance_to(s: &mut Onboard, now: f64, tx: &mut Tx) -> bool {
    s.now = now;
    tx.trace_channel("onboarding.step", "phase", s.step() as u32 as f32);
    tx.trace_channel("onboarding.mic", "level", s.listening_peak().unwrap_or(0.0));
    if let Some(demo) = s.beat.demo() {
        let sent_seen = demo.sent_seen;
        let hex_seen = demo.hex_seen;
        // A sent `"Without Hex"` reply lifts out of the field into its bubble.
        let sent = versus::sent_count(s);
        for i in sent_seen..sent {
            tx.launch("typed/line0", format!("sent-bubble-{i}"));
        }
        // `"With Hex"`'s answer lifts out of the field from its first word.
        let hex_sent = versus::hex_sent(s);
        if hex_sent && !hex_seen {
            tx.launch("w0", "hex-bubble");
        }
        if let Some(demo) = s.beat.demo_mut() {
            demo.sent_seen = sent;
            demo.hex_seen = hex_sent;
        }
    }
    if s.manual_override
        && let Some(due) = s.auto_due_at
        && now >= due
    {
        s.auto_due_at = next_beat(s, now).map(|secs| now + secs);
    }

    let trying = s.interactive_try() && matches!(s.step(), Step::Try | Step::TryHeard);
    if trying && super::game::step(s, now) {
        s.hud.clear();
    } else if trying {
        // The real first run follows Hex's own dictation, which sounds its
        // own tones; a rehearsal plays one without them.
        let real = match s.rehearsal {
            Some(rehearsal) => Some(rehearsal.held(now)),
            None => s.live.as_ref().map(|live| live.listening),
        };
        let held = real.unwrap_or_else(|| physical_shortcut_held(&s.caps));
        match (s.live_hold_from(), held) {
            (None, true) => {
                s.set_live_hold_from(Some(now));
                if real.is_none() {
                    s.sfx.on_live_shortcut_down(now);
                }
            }
            (Some(_), false) => {
                s.set_live_hold_from(None);
                if real.is_none() {
                    s.sfx.on_live_shortcut_up(now);
                }
            }
            _ => {}
        }
        let partial = match s.rehearsal {
            Some(rehearsal) => rehearsal.partial(now),
            None => crate::dictation::live_text::current(),
        };
        s.dictated.hear(partial.as_ref(), now);
        if s.live.as_ref().is_some_and(|live| {
            matches!(
                live.practice,
                Practice::TooShort | Practice::NothingHeard | Practice::Failed
            )
        }) {
            s.dictated.forget();
        }
        if s.rehearsal.as_mut().is_some_and(|r| r.paste_due(now)) {
            s.practice.insert(ANSWER_TRY.text());
            s.on_practice_change(tx);
        }
        s.dictated.settle(now);
        let landed = s
            .beat
            .practice_mut()
            .is_some_and(|p| std::mem::take(&mut p.hud_landed));
        let holding = s.live_hold_from().is_some();
        s.hud.step(
            now,
            holding,
            crate::audio::input_level::recent(),
            landed,
            s.reduced.get(),
        );
    } else {
        if let Some(practice) = s.beat.practice_mut() {
            practice.game = None;
            practice.live_hold_from = None;
        }
        s.hud.clear();
    }

    // The conversation takes over from the plate it grew on in one frame;
    // its own surface would otherwise fade in as the plate goes, a flash.
    if versus::grown(s, s.polled, now) {
        tx.instant();
    }
    s.polled = now;
    s.sfx.advance_to(now);
    if s.beat
        .ready_from()
        .is_some_and(|from| now - from >= BUILD_SECS)
    {
        s.sfx.flush_offline_if_requested(now + 1.5);
    }
    let step = s.step();
    let mut moving = s.sfx.has_pending(now)
        || s.auto_due_at.is_some()
        || s.live_hold_from().is_some()
        || (s.interactive_try() && matches!(step, Step::Try | Step::TryHeard))
        || (step == Step::Ready && !s.reduced.get() && s.ready_age() < BUILD_SECS);
    moving |= s.dictated.moving();

    match s.beat.active_take_from() {
        Some(from) => {
            let elapsed = now - from;
            let done = s.take.finished(elapsed);
            s.partial = if done || s.streams() {
                s.take.partial(elapsed)
            } else {
                ""
            };
            s.meter = s.take.meter(elapsed);
            moving |= !done;
        }
        None => {
            let hum = ((now * 9.0).sin() * (now * 4.3).sin()).abs() as f32;
            s.meter = (0.03 + 0.04 * hum, 0.05 + 0.06 * hum);
        }
    }
    moving
}

#[cfg(test)]
mod tests {
    use super::super::fixture::ANSWER_JAY;
    use super::*;

    fn run(flow: Flow) -> Onboard {
        let mut s = Onboard::new(flow);
        s.has_key = true;
        s
    }

    #[test]
    fn a_run_resumed_at_setup_asks_only_for_what_is_missing() {
        let resumed = |mic: bool, granted: bool| {
            let mut s = run(Flow::FirstRun);
            s.mic_granted = mic;
            s.granted = granted;
            s.resume_setup();
            s.step()
        };
        assert_eq!(resumed(false, false), Step::Microphone);
        assert_eq!(resumed(true, false), Step::Accessibility);
        // Linux and Windows ask for no permissions: no Accessibility card.
        assert_eq!(resumed(true, true), Step::Try);
    }

    #[test]
    fn a_story_shows_the_key_step_then_goes_on_as_if_a_key_were_pasted() {
        let mut s = Onboard::new(Flow::FirstRun);
        assert!(!s.can_hear(), "a new install has no key");
        assert_eq!(s.step(), Step::Key);
        s.begin_live(0.0);
        let mut tx = Tx::default();
        poll(&mut s, KEY_HOLD - 0.1, &mut tx);
        assert_eq!(s.step(), Step::Key, "the key step holds a beat");
        poll(&mut s, KEY_HOLD + 0.1, &mut tx);
        assert_eq!(s.step(), Step::Parked, "the comedy follows the key");
        assert!(s.has_key, "the key step showed this run");
        assert!(!s.had_key, "no key was set when the run began");
    }

    #[test]
    fn a_key_already_set_passes_the_step() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.begin_live(0.0);
        assert_eq!(s.step(), Step::Parked);
        assert!(s.had_key, "the key step never showed");
    }

    #[test]
    fn the_practice_is_passed_over_without_a_key() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.granted = true;
        s.mic_granted = true;
        s.has_key = false;
        s.now = 10.0;
        assert_eq!(to_practice(&mut s, 10.0), None);
        assert_eq!(s.step(), Step::Ready, "no key: the practice is passed over");
    }

    #[test]
    fn the_reply_streams_while_the_shortcut_is_held() {
        let mut s = run(Flow::Versus);
        s.streams = true;
        park(&mut s, 0.0);
        if let Some(demo) = s.beat.demo_mut() {
            demo.enter_your_turn(0.0);
        }
        hear(&mut s, 0.0);
        let mut tx = Tx::default();
        poll(&mut s, 0.8, &mut tx);
        assert!(!s.partial.is_empty(), "live words while held");
        poll(&mut s, ANSWER_JAY.release + 0.1, &mut tx);
        assert_eq!(s.partial, ANSWER_JAY.text());
    }

    #[test]
    fn the_reply_on_release_shows_nothing_while_held() {
        let mut s = run(Flow::Versus);
        s.streams = false;
        park(&mut s, 0.0);
        if let Some(demo) = s.beat.demo_mut() {
            demo.enter_your_turn(0.0);
        }
        hear(&mut s, 0.0);
        let mut tx = Tx::default();
        poll(&mut s, 0.8, &mut tx);
        assert_eq!(s.partial, "");
        poll(&mut s, ANSWER_JAY.release + 0.1, &mut tx);
        assert_eq!(s.partial, ANSWER_JAY.text());
    }

    #[test]
    fn live_try_pauses_and_completes_when_real_words_paste_in() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.jump_to_try();
        assert_eq!(s.step(), Step::Try);
        s.practice.text = "Testing live dictation in Hex.".into();
        let mut tx = Tx::default();
        s.on_practice_change(&mut tx);
        assert_eq!(s.step(), Step::TryHeard);
        s.press_continue();
        assert_eq!(s.step(), Step::Accessibility);
    }

    #[test]
    fn the_practice_goes_straight_to_ready_once_both_permissions_are_on() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.granted = true;
        s.jump_to_try();
        s.practice.text = "Testing live dictation in Hex.".into();
        s.on_practice_change(&mut Tx::default());
        s.press_continue();
        assert_eq!(s.step(), Step::Ready);
    }

    #[test]
    fn the_conversation_opens_in_place_and_jay_arrives_in_it() {
        use crate::feedback::{OnboardingTone, Tone};
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.begin_live(0.0);
        let mut tx = Tx::default();
        poll(&mut s, 0.0, &mut tx);
        assert_eq!(s.step(), Step::Parked);
        assert!(!versus::waiting_to_start(&s), "no row to click");
        let opened = s.scene.lead_in();
        assert_eq!(s.typing_from(), Some(opened));
        // Empty as it comes on, then Jay's question lands in it, each line
        // with its sound, and he types again.
        assert_eq!(s.scene.shown(-opened), 0);
        assert_eq!(s.scene.shown(-0.2), 2);
        assert!(s.scene.dots(-0.2).is_some());
        poll(&mut s, opened - 0.01, &mut tx);
        let incoming = s
            .sfx
            .fired_cues()
            .iter()
            .filter(|&&(at, t, _)| at < opened && t == Tone::Onboarding(OnboardingTone::Incoming))
            .count();
        assert_eq!(incoming, 2);
        let end = opened + s.scene.duration();
        poll(&mut s, end - 0.05, &mut tx);
        assert_eq!(s.step(), Step::Parked);
        poll(&mut s, end + COMEDY_HOLD + 0.01, &mut tx);
        assert_eq!(s.step(), Step::YourTurn);
    }

    #[test]
    fn with_hex_plays_itself_after_without_hex_then_asks_for_the_microphone() {
        use crate::feedback::{OnboardingTone, Tone};
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.begin_live(0.0);
        let mut tx = Tx::default();
        poll(&mut s, 30.0, &mut tx);
        let mut now = 30.0;
        let mut shortcut = None;
        let mut steps = vec![s.step()];
        while now < 120.0 && s.step() != Step::Microphone {
            poll(&mut s, now, &mut tx);
            if s.step() == Step::Hearing {
                shortcut.get_or_insert(now);
            }
            if steps.last() != Some(&s.step()) {
                steps.push(s.step());
            }
            now += 0.05;
        }
        assert_eq!(
            steps,
            [
                Step::Parked,
                Step::YourTurn,
                Step::Hearing,
                Step::Heard,
                Step::Microphone
            ],
            "nothing asked of the user on the way"
        );
        // From `⌥` going down to the microphone, polled every 0.05 s: the
        // demo, then the end of the scene held for a beat.
        let with_hex = now - shortcut.unwrap();
        assert!(
            with_hex <= super::super::triumph::MAX_SECS + ENDING_HOLD + 0.1,
            "{with_hex:.1} s"
        );
        let demo = versus::hex_done_secs(&s);
        assert!(with_hex >= demo + ENDING_HOLD - 0.1, "{with_hex:.1} s");
        let fired = |tone: Tone| s.sfx.fired_cues().iter().any(|&(_, t, _)| t == tone);
        assert!(fired(Tone::Onboarding(OnboardingTone::ShortcutDown)));
        assert!(
            s.sfx
                .fired_cues()
                .iter()
                .any(|(_, t, _)| matches!(t, Tone::Onboarding(OnboardingTone::Triumph(_))))
        );
    }

    #[test]
    fn the_first_run_asks_for_the_microphone_then_plays_then_asks_for_accessibility() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.scripted_try = true;
        s.begin_live(0.0);
        let mut tx = Tx::default();
        let mut steps = vec![s.step()];
        let mut now = 0.0;
        while now < 120.0 && s.step() != Step::Ready {
            poll(&mut s, now, &mut tx);
            if steps.last() != Some(&s.step()) {
                steps.push(s.step());
            }
            now += 0.05;
        }
        let order: Vec<Step> = [
            Step::Parked,
            Step::Heard,
            Step::Microphone,
            Step::Try,
            Step::Accessibility,
            Step::Ready,
        ]
        .into_iter()
        .filter(|step| steps.contains(step))
        .collect();
        assert_eq!(order.len(), 6, "{steps:?}");
        let at = |step| steps.iter().position(|s| *s == step).unwrap();
        assert!(order.windows(2).all(|w| at(w[0]) < at(w[1])), "{steps:?}");
    }

    #[test]
    fn the_autoplaying_story_plays_the_game_and_reaches_ready_by_itself() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.rehearsal = Some(Rehearsal::new(true));
        s.autoplay = true;
        s.manual_override = true;
        s.auto_due_at = begin_first_run(&mut s, 0.0);
        let mut tx = Tx::default();
        let mut now = 0.0;
        let mut played = false;
        while now < 150.0 && s.step() != Step::Ready {
            poll(&mut s, now, &mut tx);
            played |= s.game().is_some();
            now += 1.0 / 60.0;
        }
        assert!(played);
        assert_eq!(s.step(), Step::Ready);
        assert!(now < 120.0, "{now}");
        let triumphs = s
            .sfx
            .fired_cues()
            .iter()
            .filter(|(_, t, _)| {
                matches!(
                    t,
                    crate::feedback::Tone::Onboarding(crate::feedback::OnboardingTone::Triumph(_))
                )
            })
            .count();
        assert_eq!(
            triumphs, 2,
            "`With Hex`'s payoff and the game's first score card"
        );
    }

    #[test]
    fn skip_shows_two_seconds_in_and_leaves_the_comedy() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.begin_live(0.0);
        let mut tx = Tx::default();
        poll(&mut s, 30.0, &mut tx);
        let opened = 30.0 + s.scene.lead_in();
        poll(&mut s, opened + 1.0, &mut tx);
        assert!(!versus::skippable(&s));
        assert!(!s.skip_scene());
        poll(&mut s, opened + 2.1, &mut tx);
        assert!(versus::skippable(&s));
        assert!(s.skip_scene());
        assert!(matches!(
            s.step(),
            Step::Microphone | Step::Accessibility | Step::Try
        ));
    }

    #[test]
    fn skip_leaves_with_hex_too() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.begin_live(0.0);
        let mut tx = Tx::default();
        poll(&mut s, 30.0, &mut tx);
        let mut now = 30.0;
        while now < 120.0 && s.step() != Step::Heard {
            poll(&mut s, now, &mut tx);
            now += 0.05;
        }
        assert!(versus::skippable(&s));
        assert!(s.skip_scene());
        assert_eq!(s.step(), Step::Microphone);
    }

    #[test]
    fn a_retimed_scene_plays_at_its_new_length() {
        let mut s = Onboard::new(Flow::FirstRun);
        let before = s.scene.duration();
        s.timing.freeze += 1.0;
        s.retime();
        assert!((s.scene.duration() - before - 1.0).abs() < 1e-9);
    }

    #[test]
    fn reduced_motion_does_not_suppress_onboarding_sounds() {
        let simulate = |reduced: bool| -> Vec<(f64, crate::feedback::Tone, u8)> {
            let mut s = Onboard::new(Flow::FirstRun);
            s.has_key = true;
            s.scripted_try = true;
            s.reduced.set(reduced);
            s.begin_live(0.0);
            let mut tx = Tx::default();
            let mut now = 0.0;
            while now < 90.0 && s.step() != Step::Ready {
                poll(&mut s, now, &mut tx);
                now += 0.05;
            }
            poll(&mut s, now + 0.3, &mut tx);
            assert_eq!(s.step(), Step::Ready);
            s.sfx.fired_cues().to_vec()
        };
        let full = simulate(false);
        let reduced = simulate(true);
        // The one exception: Reduced Motion shows the ready logo already
        // built, so only its last note sounds.
        let build = |t: &crate::feedback::Tone| {
            matches!(
                t,
                crate::feedback::Tone::Onboarding(crate::feedback::OnboardingTone::Build(_))
            )
        };
        let before = |cues: &[(f64, crate::feedback::Tone, u8)]| -> Vec<_> {
            cues.iter().filter(|(_, t, _)| !build(t)).copied().collect()
        };
        assert_eq!(before(&full), before(&reduced));
        let notes = |cues: &[(f64, crate::feedback::Tone, u8)]| -> Vec<_> {
            cues.iter()
                .filter(|(_, t, _)| build(t))
                .map(|&(_, t, _)| t)
                .collect()
        };
        assert_eq!(notes(&full).len(), 3);
        assert_eq!(
            notes(&reduced),
            [crate::feedback::Tone::Onboarding(
                crate::feedback::OnboardingTone::Build(2)
            )]
        );
        assert!(
            full.len() >= 35,
            "expected full sound track, got {}",
            full.len()
        );
    }

    #[test]
    fn jumping_between_beats_drops_previous_beat_clocks_and_flags() {
        let mut s = Onboard::new(Flow::FirstRun);
        s.has_key = true;
        s.now = 10.0;
        s.jump_to_demo();
        s.open_scene();
        if let Some(demo) = s.beat.demo_mut() {
            demo.enter_your_turn(12.0);
            demo.enter_hearing(13.0);
            demo.sent_seen = 3;
            demo.hex_seen = true;
        }
        assert!(s.typing_from().is_some());
        assert!(s.beat.active_take_from().is_some());

        // Jumping back to the key step drops demo clocks and take_from.
        s.now = 14.0;
        s.jump_to_key();
        assert_eq!(s.step(), Step::Key);
        assert!(s.demo().is_none());
        assert!(s.typing_from().is_none());
        assert!(s.beat.active_take_from().is_none());

        // Jumping to Practice gives a clean Try beat with no leaked demo take.
        s.now = 15.0;
        s.jump_to_try();
        assert_eq!(s.step(), Step::Try);
        assert_eq!(s.practice_take_from(), None);
        assert_eq!(s.hud_from(), Some(15.0));
        s.set_live_hold_from(Some(16.0));

        // Jumping to Ready drops practice hold, game, and hud_from.
        s.now = 17.0;
        s.jump_to_ready();
        assert_eq!(s.step(), Step::Ready);
        assert_eq!(s.live_hold_from(), None);
        assert!(s.game().is_none());
        assert_eq!(s.hud_from(), None);
        assert_eq!(s.ready_age(), 0.0);
    }
}
