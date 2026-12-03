//! The onboarding check (`scripts/check-onboarding.sh`, run before every
//! stable release): every onboarding scene against its approved golden in
//! both appearances. Like every golden, these render on Linux only: the
//! macOS and Windows scenes are the same window drawn from fixtures.

use super::super::onboarding_kit::live::Page;
use super::*;
use crate::desktop::onboarding::Step;

/// Every onboarding state a person can see, on macOS and on Linux and
/// Windows. An intentional change refreshes these goldens in the same PR
/// (`HEX_UPDATE_GOLDENS=1`).
pub(super) const SCENES: &[&str] = &[
    // A fresh install: setting up Hex, and the key being checked or refused.
    "onboarding",
    "mac-onboarding",
    "onboarding-key-checking",
    "onboarding-key-refused",
    "onboarding-no-key",
    // The demo.
    "onboarding-demo",
    // Permissions (macOS): to do, refused, stale entry, waiting for a
    // restart; Windows' microphone privacy switch.
    "mac-onboarding-permissions",
    "mac-onboarding-denied",
    "mac-onboarding-stale",
    "mac-onboarding-restart",
    "windows-onboarding-microphone",
    // GNOME and KDE on Wayland: the desktop's paste permission, explained.
    "onboarding-paste",
    // Your turn: the practice game, and the shortcut that didn't start.
    "onboarding-try",
    "mac-onboarding-try",
    "mac-onboarding-reopen",
    // Hex is ready.
    "onboarding-ready",
    "mac-onboarding-ready",
];

/// The optional pages: the demo and the practice.
const OPTIONAL: &[&str] = &[
    "onboarding-demo",
    "onboarding-try",
    "mac-onboarding-try",
    "mac-onboarding-reopen",
];

/// Skip shows only on the optional pages, the demo and the practice, and
/// passes over them to permissions, else Hex is ready (there is no model
/// step). It never closes onboarding.
#[test]
fn onboarding_skip() {
    for scene in SCENES {
        let rt = runtime(scene, true, PANE_SIZE);
        assert_eq!(
            rt.find("skip").is_some(),
            OPTIONAL.contains(scene),
            "{scene}: Skip"
        );
    }
    let page = |rt: &Runtime<Ui>| super::super::onboarding_kit::live::page(&rt.state);
    let skip = |rt: &mut Runtime<Ui>, scene: &str, next: Page| {
        tap(rt, "skip");
        settle(rt);
        assert_eq!(page(rt), Some(next), "{scene}: Skip lands here");
        assert!(rt.state.tour.is_some(), "{scene}: onboarding stays open");
        assert_eq!(
            rt.find("skip").is_some(),
            next == Page::Try,
            "{scene}: no Skip on {next:?}"
        );
    };

    // macOS, permissions still to grant: the demo skips to them. The key
    // step holds the run until a key is set, so the fresh scene sets one
    // and plays on to the demo.
    let mut rt = runtime("mac-onboarding", true, PANE_SIZE);
    rt.update(|ui, _| {
        ui.api_key.source = super::super::api_key::Source::fixture();
        ui.settings.mai.endpoint = "hex-fixture".into();
        super::super::onboarding_kit::live::fixture_resume(ui, Page::Demo)
    });
    settle(&mut rt);
    assert_eq!(page(&rt), Some(Page::Demo));
    skip(&mut rt, "mac demo", Page::Permissions);

    // Nothing left to set up: the demo and the practice skip to Hex is ready.
    let mut rt = runtime("onboarding-demo", true, PANE_SIZE);
    skip(&mut rt, "onboarding-demo", Page::Ready);
    for scene in ["onboarding-try", "mac-onboarding-try"] {
        let mut rt = runtime(scene, true, PANE_SIZE);
        skip(&mut rt, scene, Page::Ready);
    }
}

/// The mic note follows the shortcut: Hold says hold, Toggle says tap,
/// and a mic released while idle has nothing to explain.
#[test]
fn the_mic_note_follows_the_shortcut() {
    let note = |toggle: bool, release: bool| {
        let mut ui = Ui::with(AppSettings::default(), Service::Fixture(Vec::new()));
        super::super::onboarding_kit::scenes::mac_first_run(
            &mut ui,
            crate::rune_ui::onboarding::MacStep::TryIt,
            Page::Try,
        );
        // Each poll reads both from settings again.
        if toggle {
            ui.settings.shortcut_mode = crate::dictation::ShortcutMode::Toggle;
        }
        ui.settings.release_microphone_while_idle = release;
        let s = ui.first_run.as_mut().expect("the first run is open");
        s.toggle = toggle;
        if let Some(live) = s.live.as_mut() {
            live.release_microphone = release;
        }
        texts(&runtime_for(ui, true, PANE_SIZE))
            .into_iter()
            .find(|t| t.starts_with("It only records"))
    };
    let hold = note(false, false).expect("the note shows");
    assert!(
        hold.starts_with("It only records while you hold "),
        "{hold}"
    );
    let tap = note(true, false).expect("the note shows");
    assert!(tap.starts_with("It only records after you tap "), "{tap}");
    assert_eq!(note(false, true), None, "no note once the mic is released");
}

#[test]
fn onboarding_goldens() {
    let _goldens = Goldens::collect();
    for scene in SCENES {
        for dark in [true, false] {
            check_golden(scene, dark, PANE_SIZE);
        }
    }
}

/// The practice and Hex is ready speak the interface language, the
/// shortcut's keycaps sitting where the translation puts `{keys}`.
#[test]
fn the_practice_and_ready_pages_are_translated() {
    let shown = |scene: &str| {
        let mut rt = runtime(scene, true, PANE_SIZE);
        crate::desktop::i18n::apply(Some("zh"));
        settle(&mut rt);
        texts(&rt)
    };
    let english = [
        "Hold",
        "Tap",
        "Not recording",
        "and answer the one that's lit.",
        "anywhere, then talk.",
        "to answer",
        "Keyboard mode",
        "Hex is ready",
    ];
    for (scene, expected) in [
        (
            "mac-onboarding-try",
            &["按住", "，回复亮起的那条。", "未在录音", "回复"][..],
        ),
        (
            "mac-onboarding-ready",
            &["在任何地方按住", "，然后开口说。"][..],
        ),
    ] {
        let shown = shown(scene);
        for text in expected {
            assert!(
                shown.iter().any(|t| t == text),
                "{scene}: {text}: {shown:?}"
            );
        }
        for text in english {
            assert!(
                !shown.iter().any(|t| t == text),
                "{scene}: {text}: {shown:?}"
            );
        }
    }
}

/// A shortcut that didn't start leaves only the way out: no hold prompt or
/// idle pill inviting a press that does nothing, and one Reopen Hex.
#[test]
fn a_shortcut_that_did_not_start_shows_only_reopen() {
    let rt = runtime("mac-onboarding-reopen", true, PANE_SIZE);
    let shown = texts(&rt);
    assert!(
        !shown
            .iter()
            .any(|t| t == "and answer the one that's lit." || t == "and say anything."),
        "{shown:?}"
    );
    assert!(rt.find("idle-pill").is_none(), "no idle pill");
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.path.ends_with("/reopen-hex"))
            .count(),
        1,
        "one Reopen Hex"
    );
    assert!(
        shown.iter().any(|t| t == "Hex's shortcut didn't start."),
        "{shown:?}"
    );
}

/// A ready page on `caps` with its login item as `login`, so the ask shows,
/// and a shortcut that `tap`s to start or holds.
fn ready_with_login(
    caps: platform::Capabilities,
    login: crate::desktop::login_item::LoginItemStatus,
    tap: bool,
) -> Ui {
    let mut ui = portal_fixture();
    ui.platform.caps = caps;
    ui.platform.login_item = Some(login);
    ui.settings.shortcut_mode = if tap {
        crate::dictation::ShortcutMode::Toggle
    } else {
        crate::dictation::ShortcutMode::Hold
    };
    super::super::onboarding::fixture(&mut ui, Step::Setup);
    ui.api_key.source = super::super::api_key::Source::fixture();
    ui.settings.mai.endpoint = "hex-fixture".into();
    super::super::onboarding::poll(&mut ui);
    super::super::onboarding_kit::live::fixture(&mut ui, Page::Ready);
    ui
}

/// The launch-at-login ask in the platform's own words: a Mac and its menu
/// bar, a Windows computer and its system tray, a Linux computer in the
/// background.
#[test]
fn the_login_ask_speaks_each_platforms_wording() {
    use crate::desktop::login_item::LoginItemStatus;

    let mac = texts(&runtime("mac-onboarding-ready", true, PANE_SIZE));
    assert!(
        mac.contains(&"Open Hex when your Mac starts?".to_owned()),
        "{mac:?}"
    );
    assert!(
        mac.contains(&"It's tiny. It naps in your menu bar until you hold the key.".to_owned()),
        "{mac:?}"
    );

    for (caps, place) in [
        (platform::Capabilities::WINDOWS, "your system tray"),
        (platform::Capabilities::LINUX, "the background"),
    ] {
        for (tap, start) in [(false, "hold"), (true, "tap")] {
            let off = texts(&runtime_for(
                ready_with_login(caps, LoginItemStatus::Disabled, tap),
                true,
                PANE_SIZE,
            ));
            assert!(
                off.contains(&"Open Hex when your computer starts?".to_owned()),
                "{caps:?}: {off:?}"
            );
            assert!(
                off.contains(&format!(
                    "It's tiny. It naps in {place} until you {start} the key."
                )),
                "{caps:?}: {off:?}"
            );
            assert!(
                !off.iter()
                    .any(|text| text.contains("Mac") || text.contains("menu bar")),
                "{caps:?}: {off:?}"
            );
        }

        let on = texts(&runtime_for(
            ready_with_login(caps, LoginItemStatus::Enabled, false),
            true,
            PANE_SIZE,
        ));
        assert!(
            on.contains(&"Hex opens when your computer starts.".to_owned()),
            "{caps:?}: {on:?}"
        );
        assert!(
            !on.iter()
                .any(|text| text.contains("Mac") || text.contains("menu bar")),
            "{caps:?}: {on:?}"
        );
    }
}
