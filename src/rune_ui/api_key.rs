//! The API keys as the window knows them, one per service (ElevenLabs and
//! the Azure resource MAI-Transcribe runs on): where the key in use comes
//! from, the field a new one is typed into, and the check that asks the
//! service whether a key works, and the Get API key link to where a key is
//! made. Settings › General › Transcription and the first run's key step
//! (ElevenLabs only) share it.
//!
//! The key itself stays in the field and in `transcription::api_key`. The
//! window shows only its last four characters, and a fixture never reads,
//! saves, or checks a real one.

use std::sync::mpsc::{Receiver, TryRecvError};

use rune::{El, TextEdit, row, text};
use rune_kit::{Button, ButtonVariant};
use rune_theme_opencode::icons::OUTLINE_ARROW_UP_RIGHT;

use super::Ui;
use super::controls::{Paint, PushSize};
use crate::desktop::i18n::tr;
use crate::transcription::api_key;
use crate::transcription::error::{Failure, TranscribeError};
use crate::transcription::provider::Provider;

/// How often the window reads where the keys come from while it shows them,
/// so one set with `hex key set` appears without a restart.
const READ_EVERY: f64 = 1.0;

/// Where the key in use comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Source {
    #[default]
    NotSet,
    /// Saved in Hex's data folder, as [`api_key::redacted`] shows it.
    Saved(String),
    /// The service's environment variable, which is not Hex's to change.
    Environment,
}

impl Source {
    /// The key requests to `provider` are sent with.
    pub(super) fn read(provider: Provider) -> Self {
        match provider.keys().current() {
            None => Self::NotSet,
            Some(found) => match found.source {
                api_key::Source::Environment => Self::Environment,
                api_key::Source::File => Self::Saved(api_key::redacted(&found.secret)),
            },
        }
    }

    /// A saved key as scenes and tests show one.
    pub(super) fn fixture() -> Self {
        Self::Saved(api_key::redacted("sk_fixture_0123456789abcdef"))
    }
}

/// What the last check said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Check {
    #[default]
    Idle,
    Checking,
    Works,
    /// The service's answer, or why it could not be asked.
    Failed(String),
}

pub(super) struct ApiKey {
    pub(super) source: Source,
    /// A new key, masked as it is typed.
    pub(super) field: TextEdit,
    pub(super) check: Check,
    /// Why the key could not be saved or removed.
    pub(super) error: Option<String>,
    /// The check in flight.
    pending: Option<Receiver<Result<(), String>>>,
    /// The first run's Continue: the typed key is saved once it passes.
    saving: bool,
    /// The poll clock when the source was last read.
    read_at: f64,
}

impl Default for ApiKey {
    fn default() -> Self {
        Self {
            source: Source::NotSet,
            field: TextEdit::default().secure(),
            check: Check::Idle,
            error: None,
            pending: None,
            saving: false,
            read_at: f64::NEG_INFINITY,
        }
    }
}

impl ApiKey {
    /// Whether a key is set for this service.
    pub(super) fn is_set(&self) -> bool {
        self.source != Source::NotSet
    }

    /// The key typed into the field, if any.
    fn typed(&self) -> Option<String> {
        let typed = self.field.text.trim();
        (!typed.is_empty()).then(|| typed.to_owned())
    }

    pub(super) fn has_typed(&self) -> bool {
        self.typed().is_some()
    }

    pub(super) fn checking(&self) -> bool {
        self.check == Check::Checking
    }
}

/// The Azure resource's endpoint and live deployment, as General's fields
/// hold them until saved.
#[derive(Default)]
pub(super) struct AzureFields {
    pub(super) endpoint: TextEdit,
    pub(super) deployment: TextEdit,
    /// Why the typed endpoint can't be used.
    pub(super) error: Option<String>,
}

/// Saves the typed endpoint once it is one Hex can send to, and empties the
/// field; otherwise says why it can't be used.
pub(super) fn save_endpoint(ui: &mut Ui) {
    let typed = ui.azure.endpoint.text.trim().to_owned();
    if typed.is_empty() {
        return;
    }
    if let Err(why) = crate::transcription::mai::endpoint::parse(&typed) {
        ui.azure.error = Some(sentence(
            Provider::Azure.error(Failure::BadEndpoint(why.into())),
        ));
        return;
    }
    ui.azure.error = None;
    ui.azure.endpoint.clear();
    if ui.settings.mai.endpoint != typed {
        ui.update(|settings| settings.mai.endpoint = typed);
    }
}

/// Saves the typed live deployment name and empties the field.
pub(super) fn save_deployment(ui: &mut Ui) {
    let typed = ui.azure.deployment.text.trim().to_owned();
    if typed.is_empty() {
        return;
    }
    ui.azure.deployment.clear();
    if ui.settings.mai.streaming_deployment != typed {
        ui.update(|settings| settings.mai.streaming_deployment = typed);
    }
}

/// `provider`'s key in the window.
pub(super) fn key(ui: &Ui, provider: Provider) -> &ApiKey {
    match provider {
        Provider::ElevenLabs => &ui.api_key,
        Provider::Azure => &ui.azure_key,
    }
}

fn key_mut(ui: &mut Ui, provider: Provider) -> &mut ApiKey {
    match provider {
        Provider::ElevenLabs => &mut ui.api_key,
        Provider::Azure => &mut ui.azure_key,
    }
}

/// A failure as a sentence: `TranscribeError` and `KeyStore::save` word
/// theirs to follow a colon.
pub(super) fn sentence(why: impl std::fmt::Display) -> String {
    let why = why.to_string();
    let mut characters = why.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => why,
    }
}

/// Get API key: a quiet button, with the arrow that says it leaves Hex, that
/// opens where `provider`'s key is made in the browser. Not `pressable`, it
/// is drawn at rest, for a story.
pub(super) fn get_key_button(p: Paint, provider: Provider, key: &str, pressable: bool) -> El {
    let label = tr("Get API key");
    let button = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .label_with(move |font, ink| {
            row()
                .gap(4.0)
                .center_y()
                .child(text(label).key("label").font(font).color(ink))
                .child(
                    rune::icon(&OUTLINE_ARROW_UP_RIGHT, 14.0)
                        .key("arrow")
                        .color(ink),
                )
        });
    let button = if pressable {
        button.on_press(move |ui: &mut Ui| open_key_page(ui, provider))
    } else {
        button
    };
    button.build_small_push(p.k).key(key)
}

/// Opens `provider`'s key page; a fixture opens nothing. A browser that
/// can't be opened says so under the key row.
fn open_key_page(ui: &mut Ui, provider: Provider) {
    if !ui.live() {
        return;
    }
    if let Err(error) = crate::desktop::opencode_catalog::open_url(provider.key_page()) {
        key_mut(ui, provider).error = Some(sentence(format_args!("{error:#}")));
    }
}

/// Reads where both keys come from again. True when either changed.
pub(super) fn refresh(ui: &mut Ui) -> bool {
    if !ui.live() {
        return false;
    }
    let mut changed = false;
    for provider in [Provider::ElevenLabs, Provider::Azure] {
        let source = Source::read(provider);
        let key = key_mut(ui, provider);
        changed |= source != key.source;
        key.source = source;
    }
    changed
}

/// Follows a key set or removed outside the window while `shown`, and adopts
/// finished checks. True when what shows changed.
pub(super) fn poll(ui: &mut Ui, clock: f64, shown: bool) -> bool {
    let mut changed = false;
    if shown && clock >= ui.api_key.read_at + READ_EVERY {
        ui.api_key.read_at = clock;
        changed |= refresh(ui);
    }
    for provider in [Provider::ElevenLabs, Provider::Azure] {
        let Some(pending) = &key_mut(ui, provider).pending else {
            continue;
        };
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => continue,
            Err(TryRecvError::Disconnected) => Err(sentence("the check stopped")),
        };
        key_mut(ui, provider).pending = None;
        answer(ui, provider, result);
        changed = true;
    }
    changed
}

/// Takes a check's answer. A passing check started by the first run's
/// Continue saves the typed key.
pub(super) fn answer(ui: &mut Ui, provider: Provider, result: Result<(), String>) {
    let key = key_mut(ui, provider);
    let saving = std::mem::take(&mut key.saving);
    key.check = match result {
        Ok(()) => Check::Works,
        Err(why) => Check::Failed(why),
    };
    if saving && key.check == Check::Works {
        store(ui, provider);
    }
}

/// Test: asks the service whether the typed key works, or the key in use
/// when nothing is typed. The answer arrives through [`poll`].
pub(super) fn test(ui: &mut Ui, provider: Provider) {
    start(ui, provider, false);
}

/// The first run's Continue: checks the typed ElevenLabs key and saves it
/// once ElevenLabs accepts it.
pub(super) fn check_and_save(ui: &mut Ui) {
    start(ui, Provider::ElevenLabs, true);
}

fn start(ui: &mut Ui, provider: Provider, saving: bool) {
    if key(ui, provider).checking() {
        return;
    }
    let typed = key(ui, provider).typed();
    let set = key(ui, provider).is_set();
    // Azure checks the key at the saved endpoint, so without one there is
    // nothing to ask.
    let endpoint = match provider {
        Provider::ElevenLabs => None,
        Provider::Azure => match crate::transcription::mai::endpoint_for(&ui.settings.mai) {
            Ok(endpoint) => Some(endpoint),
            Err(error) => {
                let key = key_mut(ui, provider);
                key.error = None;
                key.check = Check::Failed(sentence(error));
                return;
            }
        },
    };
    let live = ui.live();
    let waker = ui.modes.waker.clone();
    let key = key_mut(ui, provider);
    key.error = None;
    if typed.is_none() && !set {
        key.check = Check::Failed(sentence(provider.error(Failure::MissingKey)));
        return;
    }
    key.check = Check::Checking;
    key.saving = saving;
    // A fixture never reaches a service: a test answers with `answer`.
    if !live {
        return;
    }
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("hex-key-check".into())
        .spawn(move || {
            let secret = typed.or_else(|| provider.keys().current().map(|key| key.secret));
            let result = match secret {
                Some(secret) => check(provider, endpoint.as_ref(), &secret),
                None => Err(provider.error(Failure::MissingKey)),
            };
            let _ = sender.send(result.map_err(sentence));
            if let Some(waker) = waker {
                waker();
            }
        });
    match spawned {
        Ok(_) => key.pending = Some(receiver),
        Err(error) => {
            key.saving = false;
            key.check = Check::Failed(sentence(error));
        }
    }
}

fn check(
    provider: Provider,
    endpoint: Option<&crate::transcription::mai::Endpoint>,
    secret: &str,
) -> Result<(), TranscribeError> {
    match (provider, endpoint) {
        (Provider::Azure, Some(endpoint)) => {
            crate::transcription::mai::check_key_at(endpoint, secret)
        }
        (Provider::Azure, None) => Err(provider.error(Failure::MissingEndpoint)),
        (Provider::ElevenLabs, _) => crate::transcription::scribe::check_key(secret),
    }
}

/// Save: keeps the typed key for this user, replacing any saved one, and
/// checks it.
pub(super) fn save(ui: &mut Ui, provider: Provider) {
    if key(ui, provider).checking() || !store(ui, provider) {
        return;
    }
    test(ui, provider);
}

/// Saves the typed key and empties the field. False when nothing was typed
/// or it could not be saved.
fn store(ui: &mut Ui, provider: Provider) -> bool {
    let Some(typed) = key(ui, provider).typed() else {
        return false;
    };
    let saved = if ui.live() {
        provider
            .keys()
            .save(&typed)
            .map(|()| Source::read(provider))
            .map_err(|error| sentence(format!("{error:#}")))
    } else if ui.is_fixture() {
        Ok(Source::Saved(api_key::redacted(&typed)))
    } else {
        return false;
    };
    let key = key_mut(ui, provider);
    match saved {
        Ok(source) => {
            key.source = source;
            key.field.clear();
            key.error = None;
            true
        }
        Err(why) => {
            key.error = Some(why);
            false
        }
    }
}

/// Remove: forgets the saved key. A key from the environment stays.
pub(super) fn remove(ui: &mut Ui, provider: Provider) {
    let current = key(ui, provider);
    if current.checking() || !matches!(current.source, Source::Saved(_)) {
        return;
    }
    let source = if ui.live() {
        match provider.keys().clear() {
            Ok(_) => Source::read(provider),
            Err(error) => {
                key_mut(ui, provider).error = Some(sentence(format!("{error:#}")));
                return;
            }
        }
    } else {
        Source::NotSet
    };
    let key = key_mut(ui, provider);
    key.source = source;
    key.check = Check::Idle;
    key.error = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> Ui {
        Ui::with(
            crate::app_settings::AppSettings::default(),
            super::super::Service::Fixture(Vec::new()),
        )
    }

    const ELEVENLABS: Provider = Provider::ElevenLabs;
    const AZURE: Provider = Provider::Azure;

    #[test]
    fn a_saved_key_shows_only_its_tail_and_empties_the_field() {
        let mut ui = ui();
        assert!(!ui.api_key.is_set());
        ui.api_key.field.replace_text("  sk_0123456789abcdef  ");
        save(&mut ui, ELEVENLABS);
        assert_eq!(ui.api_key.source, Source::Saved("••••cdef".into()));
        assert!(ui.api_key.field.text.is_empty());
        assert_eq!(ui.api_key.check, Check::Checking, "a saved key is checked");
        answer(&mut ui, ELEVENLABS, Ok(()));
        assert_eq!(ui.api_key.check, Check::Works);
        assert!(!ui.azure_key.is_set(), "each service keeps its own key");
    }

    #[test]
    fn testing_with_no_key_says_so_without_asking_the_service() {
        let mut ui = ui();
        test(&mut ui, ELEVENLABS);
        let Check::Failed(why) = &ui.api_key.check else {
            panic!("expected a failure, got {:?}", ui.api_key.check);
        };
        assert!(why.starts_with("No ElevenLabs API key is set"), "{why}");
    }

    #[test]
    fn an_azure_key_is_checked_only_at_a_saved_endpoint() {
        let mut ui = ui();
        ui.azure_key.field.replace_text("az_0123456789abcdef");
        test(&mut ui, AZURE);
        let Check::Failed(why) = &ui.azure_key.check else {
            panic!("expected a failure, got {:?}", ui.azure_key.check);
        };
        assert!(why.starts_with("No Azure endpoint is set"), "{why}");

        ui.settings.mai.endpoint = "my-hex".into();
        test(&mut ui, AZURE);
        assert_eq!(ui.azure_key.check, Check::Checking);
        answer(&mut ui, AZURE, Ok(()));
        assert_eq!(ui.azure_key.check, Check::Works);
        assert_eq!(ui.api_key.check, Check::Idle);
    }

    #[test]
    fn the_first_runs_key_is_saved_only_once_it_passes() {
        let mut ui = ui();
        ui.api_key.field.replace_text("sk_wrong_key_00000000");
        check_and_save(&mut ui);
        assert!(ui.api_key.checking());
        let refused = ELEVENLABS.error(Failure::InvalidKey);
        answer(&mut ui, ELEVENLABS, Err(sentence(refused)));
        assert!(!ui.api_key.is_set(), "a refused key is not saved");
        assert_eq!(ui.api_key.field.text, "sk_wrong_key_00000000");
        assert_eq!(
            ui.api_key.check,
            Check::Failed("ElevenLabs refused the API key; check it in Settings".into())
        );

        check_and_save(&mut ui);
        answer(&mut ui, ELEVENLABS, Ok(()));
        assert_eq!(ui.api_key.source, Source::Saved("••••0000".into()));
        assert!(ui.api_key.field.text.is_empty());
    }

    #[test]
    fn only_an_endpoint_hex_can_send_to_is_saved() {
        let mut ui = ui();
        ui.azure
            .endpoint
            .replace_text("http://my-hex.cognitiveservices.azure.com");
        save_endpoint(&mut ui);
        assert_eq!(ui.settings.mai.endpoint, "");
        let why = ui
            .azure
            .error
            .clone()
            .expect("an unencrypted endpoint is refused");
        assert!(why.contains("https://"), "{why}");
        assert!(
            !ui.azure.endpoint.text.is_empty(),
            "the typed text stays to fix"
        );

        ui.azure.endpoint.replace_text(" my-hex ");
        save_endpoint(&mut ui);
        assert_eq!(ui.settings.mai.endpoint, "my-hex");
        assert_eq!(ui.azure.error, None);
        assert!(ui.azure.endpoint.text.is_empty());
    }

    #[test]
    fn only_a_saved_key_can_be_removed() {
        let mut ui = ui();
        ui.azure_key.source = Source::Environment;
        remove(&mut ui, AZURE);
        assert_eq!(ui.azure_key.source, Source::Environment);
        ui.azure_key.source = Source::fixture();
        ui.azure_key.check = Check::Works;
        remove(&mut ui, AZURE);
        assert_eq!(ui.azure_key.source, Source::NotSet);
        assert_eq!(ui.azure_key.check, Check::Idle);
    }
}
