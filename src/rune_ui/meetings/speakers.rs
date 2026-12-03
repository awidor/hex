//! A diarized meeting's voices on its detail card: what each is called and
//! how long it spoke, with Rename… and This is me in its menu, the calendar's
//! attendees offered as names, and Identify speakers after a final pass
//! that couldn't tell the voices apart.

use super::*;
use crate::meeting::Label;

/// One voice the final pass told apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::rune_ui) struct Speaker {
    pub(in crate::rune_ui) id: u16,
    pub(in crate::rune_ui) label: Label,
    /// The summed spans of its lines.
    pub(in crate::rune_ui) talk_ms: u64,
    pub(in crate::rune_ui) is_you: bool,
    /// A name the notes writer read in the transcript, until the voice has
    /// one.
    pub(in crate::rune_ui) suggested: Option<String>,
}

impl Speaker {
    /// The label in the interface's language; a name stays as typed.
    pub(in crate::rune_ui) fn shown(&self) -> String {
        shown_label(&self.label)
    }
}

/// What the interface calls `label`.
pub(in crate::rune_ui) fn shown_label(label: &Label) -> String {
    match label {
        Label::You => tr("You").into(),
        Label::Them => tr("Them").into(),
        Label::Speaker => tr("Speaker").into(),
        Label::Numbered(number) => tr_fill("Speaker {}", &number.to_string()),
        Label::Named(name) => name.clone(),
    }
}

/// The Speakers block, or nothing for a meeting whose voices nobody told
/// apart and that can't be asked to.
pub(super) fn section(ui: &Ui, p: Paint, meeting: &Meeting, layer: &mut Vec<El>) -> Option<El> {
    let heading = body_heading(p, "speakers-label", tr("Speakers"));
    let block = col().key("speakers").gap(8.0).child(heading);
    if meeting.identifying {
        return Some(
            block.child(
                row()
                    .key("speakers-running")
                    .gap(8.0)
                    .center_y()
                    .child(Loader::new().build(p.k))
                    .child(
                        text(tr("Identifying speakers…"))
                            .font(DESCRIPTION)
                            .color(p.faint()),
                    ),
            ),
        );
    }
    if let Some(error) = &meeting.speakers_error {
        let id = meeting.id.clone();
        return Some(
            block
                .child(error_panel(
                    p,
                    "speakers-error",
                    tr("Speakers could not be told apart."),
                    error,
                    Tone::Warning,
                ))
                .child(row().key("speakers-retry").child(button(
                    p,
                    "meeting-identify-speakers",
                    tr("Identify speakers"),
                    ButtonKind::Secondary,
                    move |ui: &mut Ui, _| identify(ui, id.clone()),
                ))),
        );
    }
    if meeting.speakers.is_empty() {
        return None;
    }
    let mut rows = col().key("speaker-rows").gap(4.0);
    for speaker in &meeting.speakers {
        let naming = ui.meetings.naming.as_ref() == Some(&(meeting.id.clone(), speaker.id));
        rows = rows.child(if naming {
            naming_row(ui, p, meeting, speaker)
        } else {
            speaker_row(ui, p, meeting, speaker, layer)
        });
    }
    Some(block.child(rows))
}

fn speaker_row(ui: &Ui, p: Paint, meeting: &Meeting, speaker: &Speaker, layer: &mut Vec<El>) -> El {
    let shown = speaker.shown();
    let open = ui.open == Some(Menu::Speaker(speaker.id));
    let mut menu = KitMenu::new(format!("speaker-menu{}", speaker.id))
        .placement(Placement::BottomEnd)
        .gutter(4.0)
        .min_width(180.0)
        .open(open)
        .on_close(|ui: &mut Ui| ui.open = None);
    let (id, voice) = (meeting.id.clone(), speaker.id);
    menu = menu.item(MenuItem::new(tr("Rename…")).on_select(move |ui: &mut Ui| {
        start_naming(ui, &id, voice);
    }));
    if !speaker.is_you {
        let id = meeting.id.clone();
        menu = menu.item(
            MenuItem::new(tr("This is me")).on_select(move |ui: &mut Ui| {
                ui.open = None;
                ask(
                    ui,
                    MeetingRequest::MarkYou {
                        id: id.clone(),
                        speaker: voice,
                    },
                );
            }),
        );
    }
    let trigger = ld::quiet_action(
        p,
        "speaker-more",
        &MORE_ICON,
        None,
        tr("More"),
        Some(open),
        move |ui: &mut Ui, _| {
            ui.open = (ui.open != Some(Menu::Speaker(voice))).then_some(Menu::Speaker(voice));
        },
    );
    let suggestion = speaker.suggested.clone().map(|name| {
        let id = meeting.id.clone();
        Button::new(format!("{name}?"))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .on_press(move |ui: &mut Ui| {
                ask(
                    ui,
                    MeetingRequest::NameSpeaker {
                        id: id.clone(),
                        speaker: voice,
                        name: Some(name.clone()),
                    },
                );
            })
            .build(p.k)
            .key("speaker-suggestion")
    });
    row()
        .key(format!("speaker{}", speaker.id))
        .gap(12.0)
        .center_y()
        .role("group")
        .label(shown.clone())
        .child(
            text(shown)
                .key("name")
                .font(p.k.ty.body_medium)
                .color(p.text())
                .grow(1.0)
                .shrink(),
        )
        .children(suggestion)
        .child(
            text(length(speaker.talk_ms))
                .key("talk-time")
                .font(p.tabular(p.description()))
                .color(p.muted()),
        )
        .child(menu.trigger(trigger).build(p.k, layer))
}

/// The voice's name field with Save and Cancel, and the calendar's
/// attendees not yet used as names to pick from.
fn naming_row(ui: &Ui, p: Paint, meeting: &Meeting, speaker: &Speaker) -> El {
    let field = row()
        .key(format!("speaker{}-naming", speaker.id))
        .gap(6.0)
        .center_y()
        .child(
            TextInput::new(&ui.meetings.speaker_name)
                .label(tr("Name"))
                .width(Some(200.0))
                .on_edit(|ui: &mut Ui| &mut ui.meetings.speaker_name)
                .on_submit(|ui: &mut Ui, _| finish_naming(ui))
                .build(p.k)
                .key("speaker-name-field"),
        )
        .child(
            Button::new(tr("Save"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|ui: &mut Ui| finish_naming(ui))
                .build(p.k)
                .key("speaker-save-name"),
        )
        .child(
            Button::new(tr("Cancel"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|ui: &mut Ui| ui.meetings.naming = None)
                .build(p.k)
                .key("speaker-cancel-name"),
        );
    let taken: Vec<String> = meeting
        .speakers
        .iter()
        .filter_map(|voice| match &voice.label {
            Label::Named(name) => Some(name.to_lowercase()),
            _ => None,
        })
        .collect();
    let suggestions: Vec<&String> = meeting
        .attendees
        .iter()
        .filter(|name| !taken.contains(&name.to_lowercase()))
        .take(6)
        .collect();
    if suggestions.is_empty() {
        return field;
    }
    let mut picks = row().key("speaker-suggestions").gap(6.0).flex_wrap();
    for (index, name) in suggestions.into_iter().enumerate() {
        let name = name.clone();
        picks = picks.child(
            Button::new(name.clone())
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(move |ui: &mut Ui| {
                    ui.meetings.speaker_name = TextEdit::new(name.clone());
                    finish_naming(ui);
                })
                .build(p.k)
                .key(format!("speaker-suggestion{index}")),
        );
    }
    col()
        .key(format!("speaker{}-naming-block", speaker.id))
        .gap(6.0)
        .child(field)
        .child(picks)
}

fn start_naming(ui: &mut Ui, id: &str, speaker: u16) {
    ui.open = None;
    let current = ui
        .meetings
        .meeting(id)
        .and_then(|meeting| meeting.speakers.iter().find(|voice| voice.id == speaker))
        .and_then(|voice| match &voice.label {
            Label::Named(name) => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_default();
    ui.meetings.speaker_name = TextEdit::new(current);
    ui.meetings.naming = Some((id.to_string(), speaker));
}

/// Saves the typed name; an empty one clears the voice's name.
fn finish_naming(ui: &mut Ui) {
    let Some((id, speaker)) = ui.meetings.naming.take() else {
        return;
    };
    let name = ui.meetings.speaker_name.text.trim().to_string();
    let asked = ask(
        ui,
        MeetingRequest::NameSpeaker {
            id: id.clone(),
            speaker,
            name: (!name.is_empty()).then(|| name.clone()),
        },
    );
    if asked
        && ui.host.is_fixture()
        && let Some(voice) = ui
            .meetings
            .meetings
            .iter_mut()
            .find(|meeting| meeting.id == id)
            .and_then(|meeting| {
                meeting
                    .speakers
                    .iter_mut()
                    .find(|voice| voice.id == speaker)
            })
        && !name.is_empty()
    {
        voice.label = Label::Named(name);
    }
}

fn identify(ui: &mut Ui, id: String) {
    if ask(ui, MeetingRequest::IdentifySpeakers(id.clone()))
        && let Some(meeting) = ui.meetings.meetings.iter_mut().find(|m| m.id == id)
    {
        // Shown at once; the next listing confirms it.
        meeting.speakers_error = None;
        meeting.identifying = true;
    }
}
