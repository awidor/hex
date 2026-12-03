//! Settings › General › Transcription: the model and the service it runs at
//! (ElevenLabs Scribe, or MAI-Transcribe-2.5 on an Azure resource), that
//! service's API key (and Azure's endpoint), the language dictation is
//! transcribed in, which text a dictation pastes, and how the transcript is
//! written.

use rune::{El, row, text};
use rune_kit::{Button, ButtonVariant, TextInput};

use super::super::api_key::{self, Check, Source};
use super::super::controls::{
    CardRow, DESCRIPTION, METRICS, Paint, PushSize, folding, icon_described_row, icon_row,
    icon_toggle_row, note,
};
use super::super::icons::{CHECKS, ERASER, GLOBE, HASH, KEY, LANGUAGES, RADIO, WAVE};
use super::super::{Menu, Request, Ui};
use super::{pick_row, pick_select, quiet_select};
use crate::desktop::i18n::{tr, tr_fill};
use crate::transcription::models::{self as transcription_models, TranscriptionModelId};
use crate::transcription::provider::Provider;
use crate::transcription::scribe::{FinalText, NumbersFormat};

/// The field a new key, endpoint, or deployment is pasted into.
const KEY_WIDTH: f32 = 180.0;

/// The section's rows.
pub(super) fn rows(ui: &Ui, p: Paint, layer: &mut Vec<El>) -> Vec<CardRow> {
    let settings = &ui.settings.scribe;
    let provider = ui.settings.transcription.model.provider();
    let mut rows: Vec<CardRow> = vec![model_row(ui, p, layer).into()];
    if provider == Provider::Azure {
        rows.extend(endpoint_rows(ui, p));
    }
    rows.extend(key_rows(ui, p, provider));
    rows.push(sent_row(p, provider).into());
    rows.push(language_row(ui, p, layer).into());
    // Chinese script conversion nests under Language.
    rows.extend(super::chinese::rows(ui, p, layer));
    let (final_text, final_text_color) = match doubled_usage(ui, provider) {
        Some(warning) => (warning, p.warning()),
        None => (final_text_note(settings.final_text).to_string(), p.muted()),
    };
    rows.push(
        icon_described_row(
            p,
            "final-text",
            &CHECKS,
            tr("Final text"),
            Some((final_text.clone(), final_text_color)),
            pick_select(
                ui,
                p,
                "final-text",
                tr("Final text"),
                vec![tr("Batch"), tr("Live")],
                FinalText::ALL
                    .iter()
                    .position(|choice| *choice == settings.final_text)
                    .unwrap_or(0),
                |ui, index| {
                    let choice = FinalText::ALL[index];
                    if ui.settings.scribe.final_text != choice {
                        ui.update(|settings| settings.scribe.final_text = choice);
                    }
                },
                layer,
            ),
        )
        .into(),
    );
    if provider == Provider::Azure {
        rows.push(deployment_row(ui, p).into());
    }
    let fillers = tr("Also drops false starts and sounds that aren't speech");
    rows.push(
        icon_toggle_row(
            p,
            "no-verbatim",
            &ERASER,
            tr("Leave out filler words"),
            fillers,
            settings.no_verbatim,
            |ui: &mut Ui| {
                let on = !ui.settings.scribe.no_verbatim;
                ui.update(|settings| settings.scribe.no_verbatim = on);
            },
        )
        .into(),
    );
    // MAI-Transcribe has no choice of how numbers are written.
    if provider == Provider::ElevenLabs {
        rows.push(pick_row(
            ui,
            p,
            "numbers-format",
            &HASH,
            tr("Numbers"),
            vec![tr("Auto"), tr("Digits"), tr("Words")],
            NumbersFormat::ALL
                .iter()
                .position(|format| *format == settings.numbers_format)
                .unwrap_or(0),
            |ui, index| {
                let format = NumbersFormat::ALL[index];
                if ui.settings.scribe.numbers_format != format {
                    ui.update(|settings| settings.scribe.numbers_format = format);
                }
            },
            layer,
        ));
    }
    rows
}

/// That audio leaves this computer and for whom, beside the link to where
/// that service's key is made.
fn sent_row(p: Paint, provider: Provider) -> El {
    let link = match provider {
        Provider::ElevenLabs => "get-api-key",
        Provider::Azure => "get-azure-key",
    };
    row()
        .key("transcription-sent")
        .px(METRICS.row_px)
        .py(4.0)
        .gap(12.0)
        .center_y()
        .child(
            text(sent(provider))
                .key("copy")
                .font(DESCRIPTION)
                .color(p.muted())
                .wrap()
                .grow(1.0),
        )
        .child(api_key::get_key_button(p, provider, link, true))
}

/// That audio leaves this computer, and for whom.
fn sent(provider: Provider) -> &'static str {
    match provider {
        Provider::ElevenLabs => tr("Audio you dictate is sent to ElevenLabs for transcription"),
        Provider::Azure => tr("Audio you dictate is sent to Microsoft for transcription"),
    }
}

/// The warning that replaces Final text's note while a lab that shows live
/// words has each dictation sent to the service twice.
fn doubled_usage(ui: &Ui, provider: Provider) -> Option<String> {
    use crate::labs::Feature;
    // Live typing exists on a Wayland session only, as its Labs card does.
    let lab = crate::labs::doubling_usage(&ui.settings, |feature| {
        feature != Feature::LiveTyping || ui.platform.wayland
    })?;
    let name = match lab {
        Feature::LiveTyping => tr("Live typing"),
        _ => tr("Live text"),
    };
    Some(match provider {
        Provider::ElevenLabs => tr_fill(
            "{} is on in Labs, so each dictation is sent to ElevenLabs twice, roughly doubling your usage. Live sends it once",
            name,
        ),
        Provider::Azure => tr_fill(
            "{} is on in Labs, so each dictation is sent to Microsoft twice, roughly doubling your usage. Live sends it once",
            name,
        ),
    })
}

/// What each Final text choice trades.
fn final_text_note(choice: FinalText) -> &'static str {
    match choice {
        FinalText::Batch => tr("Most accurate: the whole clip is transcribed when you release"),
        FinalText::Live => tr("Fastest: uses the live model's text"),
    }
}

/// Which model transcribes, named with the company its audio goes to.
/// Choosing one keeps the language when it can be told it, else detects it.
fn model_row(ui: &Ui, p: Paint, layer: &mut Vec<El>) -> El {
    let models = transcription_models::all_models();
    let labels: Vec<String> = models
        .iter()
        .map(|model| format!("{} · {}", model.name, model.id.provider().company()))
        .collect();
    let ids: Vec<TranscriptionModelId> = models.iter().map(|model| model.id).collect();
    let selected = ids
        .iter()
        .position(|id| *id == ui.settings.transcription.model)
        .unwrap_or(0);
    let control = quiet_select(
        ui,
        p,
        Menu::Pick("transcription-model"),
        "transcription-model-control".to_owned(),
        tr("Model"),
        labels,
        selected,
        move |ui, index| {
            if let Some(id) = ids.get(index) {
                choose_model(ui, *id);
            }
        },
        layer,
    );
    icon_row(p, "transcription-model", &WAVE, tr("Model"), None, control)
}

/// Asks the host to transcribe with `model` from now on, in the language
/// already chosen when the model can be told it.
fn choose_model(ui: &mut Ui, model: TranscriptionModelId) {
    ui.open = None;
    if ui.settings.transcription.model == model {
        return;
    }
    let language = transcription_models::definition(model)
        .language_for(&ui.settings.transcription.language)
        .to_owned();
    ui.send(Request::ChooseModel { model, language });
}

/// Where the key in use comes from, in the row's description: a missing
/// key reads as the problem it is.
fn key_status(ui: &Ui, p: Paint, provider: Provider) -> (String, rune::Color) {
    match &api_key::key(ui, provider).source {
        Source::NotSet => (
            tr("Not set. Dictation won't work until you add one").to_owned(),
            p.danger(),
        ),
        Source::Saved(redacted) => (tr_fill("{} saved in Hex", redacted), p.muted()),
        Source::Environment => (
            tr_fill(
                "From the {} environment variable",
                provider.keys().environment,
            ),
            p.muted(),
        ),
    }
}

/// The element keys of one service's key rows.
struct KeyRowKeys {
    row: &'static str,
    controls: &'static str,
    field: &'static str,
    save: &'static str,
    test: &'static str,
    remove: &'static str,
    result: &'static str,
    fold: &'static str,
}

const ELEVENLABS_KEYS: KeyRowKeys = KeyRowKeys {
    row: "api-key",
    controls: "api-key-controls",
    field: "api-key-field",
    save: "api-key-save",
    test: "api-key-test",
    remove: "api-key-remove",
    result: "api-key-result",
    fold: "api-key-result-fold",
};

const AZURE_KEYS: KeyRowKeys = KeyRowKeys {
    row: "azure-key",
    controls: "azure-key-controls",
    field: "azure-key-field",
    save: "azure-key-save",
    test: "azure-key-test",
    remove: "azure-key-remove",
    result: "azure-key-result",
    fold: "azure-key-result-fold",
};

/// `provider`'s key row and what its last check or save said. A key from
/// the environment is read-only here: it can be tested, never replaced or
/// removed.
fn key_rows(ui: &Ui, p: Paint, provider: Provider) -> Vec<CardRow> {
    let (keys, title) = match provider {
        Provider::ElevenLabs => (ELEVENLABS_KEYS, tr("ElevenLabs API key")),
        Provider::Azure => (AZURE_KEYS, tr("Azure API key")),
    };
    let state = api_key::key(ui, provider);
    let busy = state.checking();
    let mut controls = row().key(keys.controls).gap(8.0).center_y();
    if state.source != Source::Environment {
        controls = controls
            .child(
                TextInput::new(&state.field)
                    .secure()
                    .label(title)
                    .placeholder(tr("Paste your API key"))
                    .width(Some(KEY_WIDTH))
                    .disabled(busy)
                    .on_edit(move |ui: &mut Ui| match provider {
                        Provider::ElevenLabs => &mut ui.api_key.field,
                        Provider::Azure => &mut ui.azure_key.field,
                    })
                    .on_submit(move |ui: &mut Ui, _: &mut rune::Tx| api_key::save(ui, provider))
                    .build(p.k)
                    .key(keys.field),
            )
            .child(
                Button::new(tr("Save"))
                    .variant(ButtonVariant::Neutral)
                    .disabled(busy || !state.has_typed())
                    .on_press(move |ui: &mut Ui| api_key::save(ui, provider))
                    .build_push(p.k)
                    .key(keys.save),
            );
    }
    controls = controls.child(
        Button::new(tr("Test key"))
            .variant(ButtonVariant::Neutral)
            .disabled(busy || !(state.is_set() || state.has_typed()))
            .on_press(move |ui: &mut Ui| api_key::test(ui, provider))
            .build_push(p.k)
            .key(keys.test),
    );
    if matches!(state.source, Source::Saved(_)) {
        controls = controls.child(
            Button::new(tr("Remove"))
                .variant(ButtonVariant::Neutral)
                .disabled(busy)
                .on_press(move |ui: &mut Ui| api_key::remove(ui, provider))
                .build_push(p.k)
                .key(keys.remove),
        );
    }
    let said = match (&state.error, &state.check) {
        (Some(error), _) => Some(note(keys.result, error, p.danger())),
        (None, Check::Idle) => None,
        (None, Check::Checking) => Some(note(keys.result, tr("Checking…"), p.muted())),
        (None, Check::Works) => Some(note(keys.result, tr("Key works"), p.success())),
        (None, Check::Failed(why)) => Some(note(keys.result, why, p.danger())),
    };
    vec![
        icon_described_row(
            p,
            keys.row,
            &KEY,
            title,
            Some(key_status(ui, p, provider)),
            controls,
        )
        .into(),
        folding(keys.fold, said),
    ]
}

/// The Azure resource requests go to: its name or endpoint, checked as it
/// is saved. One from the environment is read-only here.
fn endpoint_rows(ui: &Ui, p: Paint) -> Vec<CardRow> {
    let environment = crate::transcription::mai::environment_endpoint().is_some();
    let status = match crate::transcription::mai::endpoint_for(&ui.settings.mai) {
        _ if environment => (
            tr_fill(
                "From the {} environment variable",
                crate::transcription::mai::ENDPOINT_ENVIRONMENT,
            ),
            p.muted(),
        ),
        Ok(endpoint) => (tr_fill("{} saved in Hex", &endpoint.batch), p.muted()),
        Err(_) => (
            tr("Not set. Dictation won't work until you add one").to_owned(),
            p.danger(),
        ),
    };
    let mut controls = row().key("azure-endpoint-controls").gap(8.0).center_y();
    if !environment {
        controls = controls
            .child(
                TextInput::new(&ui.azure.endpoint)
                    .label(tr("Azure endpoint"))
                    .placeholder(tr("Name or endpoint"))
                    .width(Some(KEY_WIDTH))
                    .on_edit(|ui: &mut Ui| &mut ui.azure.endpoint)
                    .on_submit(|ui: &mut Ui, _: &mut rune::Tx| api_key::save_endpoint(ui))
                    .build(p.k)
                    .key("azure-endpoint-field"),
            )
            .child(
                Button::new(tr("Save"))
                    .variant(ButtonVariant::Neutral)
                    .disabled(ui.azure.endpoint.text.trim().is_empty())
                    .on_press(api_key::save_endpoint)
                    .build_push(p.k)
                    .key("azure-endpoint-save"),
            );
    }
    let said = ui
        .azure
        .error
        .as_deref()
        .map(|error| note("azure-endpoint-result", error, p.danger()));
    vec![
        icon_described_row(
            p,
            "azure-endpoint",
            &GLOBE,
            tr("Azure endpoint"),
            Some(status),
            controls,
        )
        .into(),
        folding("azure-endpoint-result-fold", said),
    ]
}

/// The deployment of MAI-Transcribe-2-Streaming that live sessions use.
fn deployment_row(ui: &Ui, p: Paint) -> El {
    let deployment = match ui.settings.mai.streaming_deployment.trim() {
        "" => crate::transcription::mai::STREAMING_MODEL,
        saved => saved,
    };
    let controls = row()
        .key("azure-deployment-controls")
        .gap(8.0)
        .center_y()
        .child(
            TextInput::new(&ui.azure.deployment)
                .label(tr("Live deployment"))
                .placeholder(tr("Deployment name"))
                .width(Some(KEY_WIDTH))
                .on_edit(|ui: &mut Ui| &mut ui.azure.deployment)
                .on_submit(|ui: &mut Ui, _: &mut rune::Tx| api_key::save_deployment(ui))
                .build(p.k)
                .key("azure-deployment-field"),
        )
        .child(
            Button::new(tr("Save"))
                .variant(ButtonVariant::Neutral)
                .disabled(ui.azure.deployment.text.trim().is_empty())
                .on_press(api_key::save_deployment)
                .build_push(p.k)
                .key("azure-deployment-save"),
        );
    icon_described_row(
        p,
        "azure-deployment",
        &RADIO,
        tr("Live deployment"),
        Some((
            tr_fill("Live text uses the {} deployment", deployment),
            p.muted(),
        )),
        controls,
    )
}

/// The language dictation is transcribed in: Auto, then the languages
/// Settings names that the model takes, by name. A code saved from the
/// command line that Settings doesn't name shows as the choice it is.
fn language_row(ui: &Ui, p: Paint, layer: &mut Vec<El>) -> El {
    let saved = ui.settings.transcription.language.as_str();
    let model = ui.settings.transcription.model;
    let codes = crate::transcription::languages::menu_order(
        &transcription_models::definition(model).language_choices(),
    );
    let mut labels: Vec<String> = codes
        .iter()
        .map(|code| transcription_models::language_name(code).to_owned())
        .collect();
    let selected = codes
        .iter()
        .position(|code| *code == saved)
        .unwrap_or_else(|| {
            labels.push(transcription_models::language_name(saved).to_owned());
            labels.len() - 1
        });
    let control = quiet_select(
        ui,
        p,
        Menu::Pick("transcription-language"),
        "transcription-language-control".to_owned(),
        tr("Language"),
        labels,
        selected,
        move |ui, index| {
            if let Some(code) = codes.get(index) {
                choose_language(ui, model, code);
            }
        },
        layer,
    );
    icon_row(
        p,
        "transcription-language",
        &LANGUAGES,
        tr("Language"),
        None,
        control,
    )
}

/// Asks the host to transcribe in `language` from now on.
fn choose_language(ui: &mut Ui, model: TranscriptionModelId, language: &str) {
    ui.open = None;
    if ui.settings.transcription.language == language {
        return;
    }
    ui.send(Request::ChooseModel {
        model,
        language: language.to_owned(),
    });
}
