//! Labs › Model switch shortcut: the plan to swap the dictation selection
//! (model and language) with the saved other one, and back.
//!
//! The other selection may name either model, so the shortcut can move
//! dictation between ElevenLabs Scribe and MAI-Transcribe-2, and with it
//! which service the audio is sent to. Nothing here writes settings, and a
//! switch that fails leaves the running selection and the saved one exactly
//! as they were.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::app_settings::{AppSettings, KeyboardModelChoice};
use crate::transcription::models::TranscriptionSelection;

/// A shortcut press asks the host to swap. The shortcut is handled on the
/// listener thread and the save lives with the window/controller, so the
/// request crosses them through this one flag.
static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Asks the running app to swap the dictation language.
pub(crate) fn request() {
    REQUESTED.store(true, Ordering::Release);
}

/// Takes a pending request, if any.
pub(crate) fn take_request() -> bool {
    REQUESTED.swap(false, Ordering::AcqRel)
}

/// Why a swap cannot happen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SwitchError {
    /// Labs › Model switch shortcut is off.
    LabOff,
    /// No other language is saved yet.
    NoOther,
    /// The saved other choice isn't a language Hex can switch to.
    Invalid(String),
    /// A shortcut is being recorded, so settings must not be written now.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Busy,
}

impl SwitchError {
    /// The HUD's one-line notice, as the interface's English template and its
    /// detail, for the cases a person has to fix. A lab that's off or a
    /// choice not made yet stays in Settings and the log.
    pub(crate) fn notice(&self) -> Option<(&'static str, &str)> {
        match self {
            Self::LabOff | Self::NoOther | Self::Busy => None,
            Self::Invalid(detail) => Some(("Couldn't switch the language: {}", detail)),
        }
    }

    /// Why Settings' transcription row says nothing happened.
    pub(crate) fn message(&self) -> String {
        match self {
            Self::LabOff => "Labs › Model switch shortcut is off".into(),
            Self::NoOther => "No other language is chosen".into(),
            Self::Invalid(detail) => format!("Couldn't switch the language: {detail}"),
            Self::Busy => "A shortcut is being recorded; try again once it is saved".into(),
        }
    }
}

impl std::fmt::Display for SwitchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

/// What one swap would do.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Plan {
    /// The selection the next dictation uses.
    pub(crate) to: TranscriptionSelection,
    /// What the shortcut swaps back to: the selection that runs now.
    pub(crate) other: KeyboardModelChoice,
}

/// The swap `settings` describe, if pressing the shortcut would do one: the
/// lab on, a saved other choice Hex can switch to, and something to switch
/// back to. `Ok(None)` is the choice already running: no reload and no save.
pub(crate) fn planned(settings: &AppSettings) -> Result<Option<Plan>, SwitchError> {
    if !crate::labs::Feature::ModelSwitchShortcut.on(settings) {
        return Err(SwitchError::LabOff);
    }
    let Some(choice) = &settings.model_switch_other else {
        return Err(SwitchError::NoOther);
    };
    // The language must be one its model can be told.
    choice
        .validate()
        .map_err(|error| SwitchError::Invalid(format!("{error:#}")))?;
    let to = TranscriptionSelection {
        model: choice.model,
        language: choice.language.clone(),
    };
    if to == settings.transcription {
        return Ok(None);
    }
    let other = KeyboardModelChoice {
        model: settings.transcription.model,
        language: settings.transcription.language.clone(),
    };
    Ok(Some(Plan { to, other }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcription::models::TranscriptionModelId;

    fn other(language: &str) -> KeyboardModelChoice {
        KeyboardModelChoice {
            model: TranscriptionModelId::ScribeV3,
            language: language.into(),
        }
    }

    fn enabled(settings: &mut AppSettings, choice: KeyboardModelChoice) {
        settings.labs.model_switch_shortcut = true;
        settings.model_switch_other = Some(choice);
    }

    /// Pressing the shortcut moves to the saved other language and keeps the
    /// one that ran as the way back.
    #[test]
    fn a_plan_moves_to_the_other_language_and_back() {
        let mut settings = AppSettings::default();
        assert_eq!(planned(&settings), Err(SwitchError::LabOff));
        enabled(&mut settings, other("es"));
        let plan = planned(&settings).unwrap().unwrap();
        assert_eq!(plan.to.language, "es");
        assert_eq!(plan.other.language, settings.transcription.language);

        let mut candidate = settings.clone();
        candidate.model_switch_other = Some(plan.other.clone());
        candidate.transcription = plan.to.clone();
        // The way back plans the reverse swap.
        let back = planned(&candidate).unwrap().unwrap();
        assert_eq!(back.to.language, plan.other.language);
        assert_eq!(back.other.language, "es");
    }

    /// The other selection may name the other model: the swap moves the
    /// service too, and the way back returns to it.
    #[test]
    fn a_swap_can_move_dictation_to_the_other_service() {
        let mut settings = AppSettings::default();
        enabled(
            &mut settings,
            KeyboardModelChoice {
                model: TranscriptionModelId::MaiTranscribe2,
                language: "de".into(),
            },
        );
        let plan = planned(&settings).unwrap().unwrap();
        assert_eq!(plan.to.model, TranscriptionModelId::MaiTranscribe2);
        assert_eq!(plan.other.model, TranscriptionModelId::ScribeV3);
        // A language MAI-Transcribe can't be told is refused.
        settings.model_switch_other = Some(KeyboardModelChoice {
            model: TranscriptionModelId::MaiTranscribe2,
            language: "hr".into(),
        });
        assert!(matches!(planned(&settings), Err(SwitchError::Invalid(_))));
    }

    /// Choosing the language already running does nothing: no reload, no
    /// save.
    #[test]
    fn the_same_language_is_a_no_op() {
        let mut settings = AppSettings::default();
        let current = settings.transcription.clone();
        enabled(&mut settings, other(&current.language));
        assert_eq!(planned(&settings), Ok(None));
    }

    /// A language that isn't one Scribe speaks is refused, and a lab that's
    /// off reports that instead.
    #[test]
    fn an_invalid_choice_and_a_lab_that_is_off_are_refused() {
        let mut settings = AppSettings::default();
        enabled(&mut settings, other("not-a-language"));
        assert!(matches!(planned(&settings), Err(SwitchError::Invalid(_))));
        settings.labs.model_switch_shortcut = false;
        assert_eq!(planned(&settings), Err(SwitchError::LabOff));
        settings.labs.model_switch_shortcut = true;
        settings.model_switch_other = None;
        assert_eq!(planned(&settings), Err(SwitchError::NoOther));
    }

    /// The binding is inactive while its lab is off or no other language is
    /// saved.
    #[test]
    fn the_shortcut_needs_its_lab_and_an_other_language() {
        use crate::app_settings::{HotkeyBinding, HotkeyKey, HotkeyModifiers};
        let binding = HotkeyBinding {
            modifiers: HotkeyModifiers {
                control: Some(crate::app_settings::ModifierSide::Either),
                shift: Some(crate::app_settings::ModifierSide::Either),
                ..HotkeyModifiers::default()
            },
            key: Some(HotkeyKey::named("f8")),
        };
        let mut settings = AppSettings {
            model_switch_other: Some(other("es")),
            model_switch_hotkey: Some(binding.clone()),
            ..AppSettings::default()
        };
        assert!(!settings.labs.model_switch_shortcut);
        assert_eq!(settings.runtime_hotkeys().model_switch, None);

        settings.labs.model_switch_shortcut = true;
        assert_eq!(
            settings.runtime_hotkeys().model_switch,
            Some(binding.runtime())
        );

        settings.model_switch_other = None;
        assert_eq!(settings.runtime_hotkeys().model_switch, None);
    }
}
