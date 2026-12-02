//! The Modes pane's application picker: the chip of one chosen application,
//! the floating catalog search, and the icons both draw.

use super::*;

/// One chosen application: its icon once the catalog lists it, its name,
/// and a remove button.
pub(crate) fn application_chip(
    ui: &Ui,
    p: Paint,
    index: usize,
    name: &str,
    remove: impl Fn(&mut Ui) + 'static,
) -> El {
    let icon = ui.modes.named_icon(name);
    row()
        .key(format!("application{index}"))
        .h(24.0)
        .pl(if icon.is_some() { 4.0 } else { 8.0 })
        .gap(if icon.is_some() { 4.0 } else { 2.0 })
        .center_y()
        .radius(p.k.radius.sm)
        .fill(p.k.c.layer_02)
        .children(icon.map(|icon| application_icon("icon", &icon, 16.0)))
        .child(
            text(name.to_owned())
                .key("name")
                .font(p.k.ty.small_medium)
                .color(p.text()),
        )
        .child(remove_button(p, ControlSize::Small, remove))
}

/// The catalog search, results, and Choose a file…, floating under the
/// element keyed `anchor` (the + that opened it), adding to the picker's
/// target; `selected` is what the target already has. Picking an app, a
/// click outside, or Escape closes it.
pub(crate) fn application_picker(
    ui: &Ui,
    p: Paint,
    selected: &[String],
    anchor: &'static str,
    layer: &mut Vec<El>,
) {
    let c = &p.k.c;
    let search = TextInput::new(&ui.modes.application_search)
        .placeholder(tr("Search applications"))
        .leading_icon(p.k.glyph.search)
        .width(None)
        .on_edit(|ui: &mut Ui| &mut ui.modes.application_search)
        .on_key(|ui: &mut Ui, event: &rune::KeyEvent, _: &mut Tx| {
            move_application_highlight(ui, event)
        })
        .on_submit(|ui: &mut Ui, _: &mut Tx| {
            let picked = {
                let selected = picked(ui);
                let query = ui.modes.application_query();
                let choices = ui.modes.application_choices(&selected);
                ui.modes
                    .application_highlight
                    .index(&query, choices.len())
                    .map(|index| choices[index].name.clone())
            };
            if let Some(name) = picked {
                add_application(ui, name);
            }
        })
        .build(p.k)
        .key("application-search");
    let choices = ui.modes.application_choices(selected);
    let query = ui.modes.application_query();
    let highlighted = ui.modes.application_highlight.index(&query, choices.len());
    let status = match &ui.modes.applications {
        Applications::NotLoaded | Applications::Loading(_) => {
            Some(tr("Finding applications…").to_string())
        }
        Applications::Loaded(all) if all.is_empty() => {
            Some(tr("No applications found.").to_string())
        }
        Applications::Loaded(_) if choices.is_empty() && !query.is_empty() => {
            Some(tr_fill("No applications match \"{}\".", &query))
        }
        Applications::Loaded(_) => None,
    };
    let mut results = col().key("application-results");
    for (index, application) in choices.into_iter().enumerate() {
        let name = application.name.clone();
        let location = application
            .path
            .parent()
            .map_or_else(String::new, |path| path.display().to_string());
        let fill = if highlighted == Some(index) {
            c.hover
        } else {
            rune::Color::TRANSPARENT
        };
        results = results.child(
            row()
                .key(format!("available{index}"))
                .fill(fill)
                .role("button")
                .label(application.name.clone())
                .px(8.0)
                .py(6.0)
                .gap(10.0)
                .center_y()
                .radius(p.k.radius.sm)
                .hover(c.hover)
                .press(c.pressed)
                .on_press(move |ui: &mut Ui| add_application(ui, name.clone()))
                .child(match ui.modes.icon(&application.path) {
                    Some(icon) => application_icon("icon", &icon, ICON_SIZE),
                    None => monogram(p, &application.name),
                })
                .child(
                    col()
                        .key("copy")
                        .grow(1.0)
                        .shrink()
                        .child(
                            text(application.name.clone())
                                .key("name")
                                .font(p.k.ty.ui_medium)
                                .color(p.text())
                                .truncate(),
                        )
                        .child(
                            text(location)
                                .key("location")
                                .font(p.k.ty.small)
                                .color(p.muted())
                                .truncate(),
                        ),
                ),
        );
    }
    let mut picker = col()
        .key("application-picker")
        .role("dialog")
        .label(tr("Add application"))
        .focus_return(anchor)
        .modal(true, close_picker)
        .w(PICKER_WIDTH)
        .shrink()
        .min_h(0.0)
        .padding(8.0)
        .gap(6.0)
        .radius(p.k.radius.md)
        .fill(c.layer_01)
        .child(search)
        .children(ui.modes.application_error.as_ref().map(|error| {
            text(error.clone())
                .key("application-error")
                .font(DESCRIPTION)
                .color(p.danger())
                .px(8.0)
                .wrap()
        }))
        .children(status.map(|status| {
            text(status)
                .key("status")
                .font(DESCRIPTION)
                .color(p.muted())
                .px(8.0)
                .py(6.0)
        }))
        .child(
            col()
                .key("viewport")
                .shrink()
                .min_h(0.0)
                .max_h(PICKER_RESULTS_HEIGHT)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(results),
        )
        .child(row().key("picker-actions").child(choose_file_button(p)))
        .anchored_fit(anchor, Side::Bottom, Align::Start, 4.0);
    for shadow in &p.k.elevation.floating {
        picker = picker.box_shadow(*shadow);
    }
    layer.push(
        el().key("application-picker-scrim")
            .role("none")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .on_press(close_picker),
    );
    layer.push(picker);
}

const PICKER_WIDTH: f32 = 340.0;
const PICKER_RESULTS_HEIGHT: f32 = 320.0;

/// "Choose a file…" opens the native file dialog.
fn choose_file_button(p: Paint) -> El {
    button(
        p,
        "choose-application-file",
        tr("Choose a file…"),
        ButtonKind::Secondary,
        |ui: &mut Ui, _| choose_application(ui),
    )
}

pub(crate) fn application_icon(key: impl Into<String>, icon: &rune::Pixels, size: f32) -> El {
    el().key(key)
        .size(size, size)
        .pixels_fit(icon, rune::SurfaceFit::Fit)
}
