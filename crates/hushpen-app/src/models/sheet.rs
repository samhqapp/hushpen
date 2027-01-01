//! The details sheet of one model, drawn over the whole window like a macOS sheet: what the model
//! is for, its facts, where it comes from and where it lives, and its checksum. Tab stays inside
//! the sheet, Esc and Done close it, and focus goes back to the row's details button.

use super::panel::{ACCURACY, SPEED, format_size, languages_text, scale, status_text};
use super::{Models, Row, details::checksum_text};
use crate::theme::{self, Palette, SECONDARY, StyledType, TOOLBAR_TITLE, space};
use crate::ui::{self, Kind};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::catalog::{ModelInfo, ModelKind};

/// What the folder button says on this system.
const SHOW_FILES: &str = match hushpen_core::os::Os::current() {
    hushpen_core::os::Os::Mac => "Show in Finder",
    hushpen_core::os::Os::Windows => "Show in File Explorer",
    _ => "Show in Files",
};

/// The sheet of the open row, or nothing while no details are open. As it opens, the scrim fades
/// in and the sheet fades in and rises a few pixels into place.
pub fn render(models: &Entity<Models>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    models.read(cx).details()?;
    let arrival = motion::enter(
        hook::id("models", "sheet.arrival"),
        motion::BASE,
        window,
        cx,
    );
    let scroll = ui::scroll_handle(hook::id("models", "sheet.place"), window, cx);
    let palette = theme::palette(cx);
    let me = models.read(cx);
    let row = me.details()?;
    let info = row.entry.info.clone();
    let focus = &me.sheet_focus;
    let remote = me.remote().map(|device| device.id.clone());
    let state = me.remote_state(row).map_or(row.state, |(state, _)| state);
    let default = row.entry.kind == ModelKind::Speech
        && me.remote_default().unwrap_or_else(|| me.effective()) == row.entry.id;
    let status = status_text(palette, state, default, remote.is_none() && row.updating);
    let can_delete = matches!(state, super::ModelState::Ready | super::ModelState::Failed);
    let delete = || {
        let models = models.clone();
        let id = row.entry.id.clone();
        ui::button(
            palette,
            hook::id("models", "sheet.delete"),
            if remote.is_some() {
                "Delete from server"
            } else {
                "Delete model"
            },
            Kind::Plain,
            Some(&focus.delete),
            true,
            move |window, cx| {
                models.update(cx, |me, cx| {
                    if me.remote().map(|device| &device.id) != remote.as_ref() {
                        return;
                    }
                    me.close_details(window, cx);
                    if let Err(error) = if remote.is_some() {
                        me.remote_delete(&id, cx)
                    } else {
                        me.delete(&id, cx)
                    } {
                        me.set_notice("MODEL_DELETE_FAILED", error);
                    }
                });
            },
        )
    };
    let mut facts = vec![fact(
        palette,
        "languages",
        "Languages",
        languages_text(row.entry.languages),
    )];
    // No benchmark page rates the speaker model or a part of a model, so their sheets claim no
    // rating.
    if matches!(
        row.entry.kind,
        ModelKind::Speech | ModelKind::Cleanup | ModelKind::Voice
    ) {
        facts.push(fact(
            palette,
            "accuracy",
            "Accuracy",
            info.as_ref().map(|i| scale(i.accuracy, ACCURACY)),
        ));
        facts.push(fact(
            palette,
            "speed",
            "Speed",
            info.as_ref().map(|i| scale(i.speed, SPEED)),
        ));
    }
    // The add-on for long recordings has no compression or memory of its own to name.
    if row.entry.kind != ModelKind::SpeechExtra {
        facts.extend([
            fact(
                palette,
                "quantization",
                "Compression",
                info.as_ref().map(|i| quantization_text(&i.quantization)),
            ),
            fact(palette, "memory", "Memory", info.as_ref().map(memory_text)),
        ]);
    }
    facts.extend([
        fact(
            palette,
            "size",
            "Size on disk",
            size_text(row, me.display_bytes(row)),
        ),
        fact(palette, "license", "License", row.entry.license.clone()),
        fact(palette, "status", "Status", status),
    ]);
    if row.entry.gated {
        let saved = me.has_token();
        facts.push(ui::fact_row(
            palette,
            hook::id("models", "sheet.row.token"),
            hook::id("models", "sheet.token"),
            "Hugging Face token",
            Some(if saved { "Saved" } else { "Not saved" }.to_owned()),
            Some(sheet_button(
                palette,
                models,
                "token.change",
                if saved {
                    "Change\u{2026}"
                } else {
                    "Add\u{2026}"
                },
                &focus.token,
                |models, cx| models.change_token(cx),
            )),
        ));
    }
    let files = ui::same_width(None, || {
        vec![
            source_row(palette, models, info.as_ref(), &focus.source),
            ui::fact_row(
                palette,
                hook::id("models", "sheet.row.location"),
                hook::id("models", "sheet.location"),
                "Location",
                Some(me.location(row)),
                Some(sheet_button(
                    palette,
                    models,
                    "show",
                    SHOW_FILES,
                    &focus.show,
                    |models, cx| models.show_files(cx),
                )),
            ),
            ui::fact_row(
                palette,
                hook::id("models", "sheet.row.checksum"),
                hook::id("models", "sheet.checksum"),
                "Checksum (SHA-256)",
                Some(checksum_text(row).replace('\n', ", ")),
                Some(sheet_button(
                    palette,
                    models,
                    "copy",
                    "Copy",
                    &focus.copy,
                    |models, cx| models.copy_checksum(cx),
                )),
            ),
        ]
    });
    let close = {
        let models = models.clone();
        move |window: &mut Window, cx: &mut App| {
            models.update(cx, |models, cx| models.close_details(window, cx));
        }
    };
    let on_key = {
        let close = close.clone();
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key.as_str() == "escape" {
                close(window, cx);
                cx.stop_propagation();
            }
        }
    };
    let footer = ui::same_width(None, || {
        div()
            .flex()
            .justify_end()
            .gap(px(space::SM))
            .children(can_delete.then(delete))
            .child(ui::button(
                palette,
                hook::id("models", "sheet.done"),
                "Done",
                Kind::Default,
                Some(&focus.done),
                true,
                close,
            ))
    });
    let sheet = ui::Sheet {
        id: hook::id("models", "sheet"),
        scrim: hook::id("models", "sheet.scrim"),
        scroll,
        label: format!("{} details", row.entry.name).into(),
        header: header(palette, row, info.as_ref()).into_any_element(),
        body: vec![
            ui::group(hook::id("models", "sheet.facts"), palette, facts).into_any_element(),
            ui::group(hook::id("models", "sheet.files"), palette, files).into_any_element(),
        ],
        footer: footer.into_any_element(),
    };
    Some(ui::sheet(palette, sheet, &focus.trap, arrival, on_key))
}

/// The name, the one-line description, and what the model suits.
fn header(palette: Palette, row: &Row, info: Option<&ModelInfo>) -> impl IntoElement {
    let line = |id: &str, text: String| {
        div()
            .id(hook::id("models", id))
            .test_support()
            .aria_label(text.clone())
            .text_token(SECONDARY)
            .text_color(palette.label_secondary)
            .child(text)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .id(hook::id("models", "sheet.title"))
                .test_support()
                .role(Role::Heading)
                .aria_label(row.entry.name.clone())
                .text_token(TOOLBAR_TITLE)
                .text_color(palette.label)
                .truncate_tight()
                .child(row.entry.name.clone()),
        )
        .children(info.map(|info| line("sheet.description", info.description.clone())))
        .children(info.map(|info| {
            line(
                "sheet.recommendedFor",
                format!("Good for: {}", info.recommended_for),
            )
        }))
}

fn fact(
    palette: Palette,
    key: &str,
    title: &'static str,
    value: impl Into<Option<String>>,
) -> AnyElement {
    ui::fact_row(
        palette,
        hook::id("models", &format!("sheet.row.{key}")),
        hook::id("models", &format!("sheet.{key}")),
        title,
        value.into(),
        None,
    )
}

/// `Q4_K_M (4-bit)`: the format and the bits of most weights, which is the first number in it.
fn quantization_text(name: &str) -> String {
    let bits: String = name
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    if bits.is_empty() {
        name.to_owned()
    } else {
        format!("{name} ({bits}-bit)")
    }
}

/// `About 320 MB idle, up to 470 MB`, or `About 1.5 GB, idle or busy` when the two round alike.
fn memory_text(info: &ModelInfo) -> String {
    let (idle, peak) = (
        format_size(info.ram_idle_bytes),
        format_size(info.ram_peak_bytes),
    );
    if idle == peak {
        format!("About {idle}, idle or busy")
    } else {
        format!("About {idle} idle, up to {peak}")
    }
}

fn size_text(row: &Row, bytes: u64) -> String {
    let size = format_size(bytes);
    match row.entry.files.len() {
        1 => size,
        count => format!("{size} in {count} files"),
    }
}

/// The source page as a link row: the host and the repository, and the external-link glyph.
fn source_row(
    palette: Palette,
    models: &Entity<Models>,
    info: Option<&ModelInfo>,
    focus: &gpui_kit::FocusHandle,
) -> AnyElement {
    let page = info.map(|info| info.source_page.trim_start_matches("https://").to_owned());
    let open = {
        let models = models.clone();
        move |_: &mut Window, cx: &mut App| models.update(cx, |models, cx| models.open_source(cx))
    };
    ui::press_row(
        palette,
        hook::id("models", "sheet.source"),
        "Open the source page",
        focus,
        page.is_some(),
        open,
    )
    .gap(px(space::LG))
    .child(div().flex_none().child("Source"))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_right()
            .text_color(palette.label_secondary)
            .child(page.unwrap_or_else(|| "Not available".to_owned())),
    )
    .child(ui::glyph(palette, IconName::ExternalLink))
    .into_any_element()
}

fn sheet_button(
    palette: Palette,
    models: &Entity<Models>,
    key: &str,
    label: &'static str,
    focus: &gpui_kit::FocusHandle,
    act: fn(&mut Models, &mut gpui_kit::Context<Models>),
) -> AnyElement {
    let models = models.clone();
    ui::button(
        palette,
        hook::id("models", &format!("sheet.{key}")),
        label,
        Kind::Plain,
        Some(focus),
        true,
        move |_: &mut Window, cx: &mut App| models.update(cx, act),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{ModelInfo, memory_text, quantization_text};

    fn memory(idle: u64, peak: u64) -> String {
        memory_text(&ModelInfo {
            description: String::new(),
            speed: 3,
            accuracy: 3,
            quantization: "F16".into(),
            ram_idle_bytes: idle,
            ram_peak_bytes: peak,
            recommended_for: String::new(),
            source_page: String::new(),
        })
    }

    #[test]
    fn memory_names_the_idle_and_the_peak_use_or_one_figure_when_they_round_alike() {
        assert_eq!(
            memory(320_000_000, 470_000_000),
            "About 320 MB idle, up to 470 MB"
        );
        assert_eq!(
            memory(1_500_000_000, 1_540_000_000),
            "About 1.5 GB, idle or busy"
        );
    }

    #[test]
    fn the_quantization_names_the_bits_of_its_first_number() {
        assert_eq!(quantization_text("F16"), "F16 (16-bit)");
        assert_eq!(quantization_text("Q5_1"), "Q5_1 (5-bit)");
        assert_eq!(quantization_text("Q4_K_M"), "Q4_K_M (4-bit)");
        assert_eq!(quantization_text("INT8"), "INT8 (8-bit)");
        assert_eq!(quantization_text("BF"), "BF");
    }
}
