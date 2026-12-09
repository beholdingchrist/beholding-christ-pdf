//! The view controls for the active document. The end slot's rail keeps the few that belong to the window (page
//! display, full screen, rotation, dock side); the page box, page stepping, zoom and fit sit in a small bar that floats
//! at the bottom right of the page area, as Acrobat's does.

use craft::behavior::kurbo::Size;
use craft::behavior::{DockSide, IconId};
use craft::pages::PageDisplay;
use craft::theme::TypeRole;
use craft::ui::buttons::{IconButton, ToggleButton};
use craft::ui::contract::{Bind, PopupKind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Text;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::{env::Env, focus};
use craft::ui::text::{TextField, ZoomField, ZoomScale};
use egui::Ui;

use crate::{DocView, PdfCraftApp};

/// Gap between the floating bar and the page area's right and bottom edges.
const BAR_MARGIN: egui::Vec2 = egui::vec2(28.0, 20.0);
/// Widths of the bar's page box and zoom field: four digits of page number, three of percent and its sign.
const PAGE_BOX_WIDTH: f32 = 64.0;
const ZOOM_WIDTH: f32 = 92.0;

/// The page box: shows the current page and goes to the one typed into it.
fn page_box(view: &mut DocView, labels: &[String], ui: &mut Ui, rect: egui::Rect) {
    // Taken once, in the pass that shows the field, also while the field is not focused.
    let reselect = std::mem::take(&mut view.page_input_reselect);
    let input_id = view.page_input_id();
    let edit = TextField::new("Current page", Bind::bound(&mut view.page_input))
        .id(input_id)
        .select_on_focus()
        .select_all(reselect)
        .submits()
        .show_at(ui, rect);
    if !edit.events.is_empty() {
        view.page_input_draft = true;
    }
    if edit.submitted {
        let typed = view.page_input.clone();
        view.go_to_typed(&typed, labels);
        view.page_input_draft = false;
    }
    if edit.escaped {
        view.page_input_draft = false;
    }
    // Navigation updates the box, never text being typed into it: the field keeps the focus after Enter, and its
    // focus is on its text part, which counts as the field.
    if !(view.page_input_draft && focus::is_focused(ui.ctx(), edit.response.id)) {
        view.page_input_draft = false;
        view.page_input = view.current_page_label(labels.get(view.current()).map(String::as_str));
    }
}

/// The zoom field: shows the view's zoom and applies what is typed into it.
fn zoom_box(view: &mut DocView, page_size: Size, ui: &mut Ui, rect: egui::Rect) {
    let field = ZoomField::new("Zoom", view.canvas_view(), page_size).scale(ZoomScale::Points).show_at(ui, rect);
    if let Some(edited) = field.view.committed() {
        view.apply_canvas_view(edited);
    }
}

/// The floating bar over `page_rect`'s bottom right corner: page box and stepping, zoom and fit. Nothing without a
/// current page to view.
pub(crate) fn floating(app: &mut PdfCraftApp, ui: &mut Ui, page_rect: egui::Rect) {
    let Some((index, id)) = app.active_ids() else { return };
    let Some(doc) = app.session.get(id) else { return };
    let page_count = doc.info.pages.len();
    let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
    let Some(view) = app.views.get_mut(index) else { return };
    let current = view.current();
    let Some(page) = doc.info.pages.get(current) else { return };
    let page_size = Size::new(f64::from(page.width.max(1.0)), f64::from(page.height.max(1.0)));
    let field_height = Env::of(ui).tokens.size.control.md;
    let label = labels.get(current).map_or("", String::as_str);
    // Out of range (an empty document) reads "Page 0 of 0", never past the end.
    let shown = if current < page_count { current + 1 } else { page_count };
    let of = crate::i18n::fmt(crate::i18n::t("Page {p} of {n}"), &[("p", &shown.to_string()), ("n", &page_count.to_string())]);
    let total = super::page_position(current, page_count, label);

    let anchor = page_rect.right_bottom() - BAR_MARGIN;
    egui::Area::new(egui::Id::unique("view_bar")).order(egui::Order::Foreground).pivot(egui::Align2::RIGHT_BOTTOM).fixed_pos(anchor).show(
        ui.ctx(),
        |ui| {
            egui::Frame::window(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    IconButton::command(IconId::new("chevron_up"), "view.previous_page").show(ui);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(PAGE_BOX_WIDTH, field_height), egui::Sense::hover());
                    page_box(view, &labels, ui, rect);
                    Text::new(if total.contains('/') { total.clone() } else { format!("/ {total}") })
                        .role(TypeRole::Caption)
                        .tooltip(of.clone())
                        .show(ui);
                    IconButton::command(IconId::new("chevron_down"), "view.next_page").show(ui);
                    ui.separator();
                    IconButton::command(IconId::new("zoom_out"), "view.zoom.out").show(ui);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(ZOOM_WIDTH, field_height), egui::Sense::hover());
                    zoom_box(view, page_size, ui, rect);
                    IconButton::command(IconId::new("zoom_in"), "view.zoom.in").show(ui);
                    IconButton::command(IconId::new("maximize_2"), "view.fit_toggle")
                        .label(crate::commands::control_label("view.fit_toggle"))
                        .show(ui);
                });
            });
        },
    );
}

/// The Claude button: opens a menu with the two ways to bring Claude in. Shown once, in the title bar: a second one would give two menus the same id.
pub(crate) fn claude_button(ui: &mut Ui) {
    let button = IconButton::new(IconId::new("sparkles")).label("Claude").popup(PopupKind::Menu).show(ui);
    Menu::new("Claude").opened_by(&button.response, Trigger::Press).show(ui, |ui, _| {
        MenuItem::command("claude.ask").show(ui);
        MenuItem::command("claude.project").show(ui);
    });
}

/// Shows the rail's cluster for the active document; nothing without one.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut Ui) {
    let Some((index, _)) = app.active_ids() else { return };
    let rail_on_right = app.rail_side == DockSide::End;
    let Some(view) = app.views.get(index) else { return };

    // The rows' marks come from the commands' checked state (the catalog), not from here.
    let display_icon = if view.view.display == PageDisplay::Single { "file-text" } else { "columns-2" };
    let display = IconButton::new(IconId::new(display_icon)).label("Page display").popup(PopupKind::Menu).show(ui);
    Menu::new("Page display").opened_by(&display.response, Trigger::Press).show(ui, |ui, _| {
        for command in [
            "view.layout.single",
            "view.layout.two_up",
            "view.continuous",
            "view.page_gaps",
            "view.layout.cover",
            "view.fit_width_scrolling",
            "view.fit_one_page",
            "view.zoom.actual_size",
            "view.zoom.page_level",
            "view.fit_visible",
            "view.read_mode",
            "view.full_screen",
        ] {
            MenuItem::command(command).show(ui);
        }
    });
    ToggleButton::command("view.full_screen").icon(IconId::new("monitor")).icon_only().show(ui);
    IconButton::command(IconId::new("rotate_cw"), "view.rotate.cw").show(ui);

    if rail_on_right {
        IconButton::command(IconId::new("panel_left"), "view.rail.left").show(ui);
    } else {
        IconButton::command(IconId::new("panel_right"), "view.rail.right").show(ui);
    }
}
