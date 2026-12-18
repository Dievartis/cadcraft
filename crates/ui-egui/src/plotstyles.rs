//! Plot Style Manager (STYLESMANAGER): the plot style tables the drawing can use (the user's
//! plot style folder, the drawing's own and the built-in ones), a table's styles in an editable
//! grid, the current layout's table and "Display plot styles" (in Model, Model's table), and
//! windows to create, rename and delete tables.
//!
//! The dialog reads the drawing and changes it only through STYLESMANAGER and PAGESETUP
//! (`app.run`), so every edit is scriptable. Changes to the drawing are undoable; changes to the
//! folder's files are written at once.

use cadcraft_color::{Color, Rgb, aci_rgb};
use cadcraft_doc::{Drawing, Entity, EntityKind};
use egui::{RichText, vec2};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::CadApp;
use crate::theme::Tokens;

/// Open the dialog for a typed or menu-invoked STYLESMANAGER (no parameters), with the plot style
/// folder read again so files added outside CADCraft show.
pub fn route(app: &mut CadApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !params.is_null() || id != "stylesmanager" {
        return None;
    }
    let _ = app.run("stylesmanager", json!({ "action": "reload" }));
    // An Escape in this command's frame belongs to the newly opened manager.
    app.esc_owned = true;
    Some(crate::docking::command(app, false, &json!({"operation":"open","panel":"plotStyles"})))
}

/// Where a table made with "New..." from a plot style table menu is used.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Assign {
    /// The page setup of a layout, or of Model (`"Model"`): set at once with PAGESETUP.
    Page(String),
    /// The Plot dialog's settings, which it keeps until OK.
    PlotDialog,
}

/// Open the manager from a plot style table menu: on `table` (its Edit... button), or with the New
/// window open (`new_for`, its New... item), whose table is then used where `new_for` says.
/// Closing the manager brings back `back`, the dialog the menu is in.
pub(crate) fn open_from(app: &mut CadApp, ctx: &egui::Context, table: Option<&str>, new_for: Option<Assign>, back: Option<&str>) {
    let _ = app.run("stylesmanager", json!({ "action": "reload" }));
    if let Some(n) = table.filter(|n| !cadcraft_doc::no_plot_style_table(n)) {
        set_temp(ctx, "pstyle_sel", n.trim().to_string());
        // The drawing's table when it has one: the one the menu's layout plots with.
        set_temp(ctx, "pstyle_where", DRAWING.to_string());
    }
    if let Some(assign) = new_for {
        let has_folder = cadcraft_engine::cmd::plotstyle_folder::location().is_some();
        set_temp(ctx, POP, Pop::New(NewForm { folder: has_folder, assign: Some(assign), ..NewForm::default() }));
    }
    app.ui.dialog = Some(match back {
        Some(b) => format!("stylesmanager:{b}"),
        None => "stylesmanager".into(),
    });
}

/// The dialog to bring back when a manager opened beside `open` closes: a dialog open beside the
/// palette, or the one the manager already returns to (`stylesmanager:<dialog>`).
pub(crate) fn return_dialog(open: Option<&str>) -> Option<&str> {
    match open? {
        "stylesmanager" => None,
        d => Some(d.strip_prefix("stylesmanager:").unwrap_or(d)),
    }
}

/// The small window open over the manager, if any.
#[derive(Clone, Default)]
enum Pop {
    #[default]
    None,
    New(NewForm),
    Rename {
        from: String,
        to: String,
        /// The folder's file rather than the drawing's table.
        folder: bool,
        error: String,
    },
    Delete {
        name: String,
        folder: bool,
    },
}

/// The New plot style table window's fields.
#[derive(Clone, Default)]
struct NewForm {
    name: String,
    named: bool,
    /// The table to start from; empty for one that keeps every object property.
    from: String,
    /// Where `from` is, when the manager's selected entry is the drawing's or the folder's: a
    /// name both hold is two tables.
    from_where: Option<&'static str>,
    description: String,
    folder: bool,
    error: String,
    focused: bool,
    /// Opened from a plot style table menu: where the new table is used.
    assign: Option<Assign>,
}

const POP: &str = "pstyle_pop";
/// Where the selected table is: a name can be both in the drawing and in the folder, and each is
/// its own entry.
const DRAWING: &str = "drawing";
const FOLDER: &str = "folder";
const BUILTIN: &str = "builtin";

fn temp<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, id: &str) -> Option<T> {
    ctx.data_mut(|d| d.get_temp::<T>(egui::Id::unique(id)))
}

fn set_temp<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, id: &str, v: T) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(id), v));
}

/// How often the open window reads the plot style folder again, in milliseconds.
const FOLDER_READ_MS: f64 = 2000.0;

/// Lineweights offered for a style, in millimetres.
const LINEWEIGHTS: [f64; 12] = [0.0, 0.09, 0.13, 0.18, 0.25, 0.3, 0.35, 0.5, 0.7, 1.0, 1.4, 2.11];

/// A command to run after the dialog is drawn.
type Action = Option<(&'static str, Value)>;

/// The manager, shown as dialog `name`: `stylesmanager`, or `stylesmanager:<dialog>` when it was
/// opened from that dialog's plot style table menu ([`open_from`]), which comes back when it closes.
pub fn dialog(app: &mut CadApp, ctx: &egui::Context, name: &str, open: &mut bool) {
    let mut action = None;
    egui::Window::new(crate::tl!("Plot Style Manager")).id(egui::Id::unique("Plot Style Manager")).open(open).default_size(vec2(900., 580.)).show(
        ctx,
        |ui| {
            action = content(app, ui);
        },
    );
    apply(app, ctx, action);
    if !*open {
        if let Some(back) = name.strip_prefix("stylesmanager:") {
            app.ui.dialog = Some(back.to_string());
        }
        set_temp(ctx, POP, Pop::None);
    }
}

pub(crate) fn panel(app: &mut CadApp, ui: &mut egui::Ui) {
    if app.ui.dialog.as_deref().is_some_and(|s| s.starts_with("stylesmanager")) {
        return;
    }
    let action = content(app, ui);
    apply(app, ui.ctx(), action);
}

fn apply(app: &mut CadApp, ctx: &egui::Context, mut action: Action) {
    if action.is_none() {
        action = pop_window(app, ctx);
    }
    if let Some((cmd, p)) = action {
        // Errors are echoed on the command line by `run`; the New and Rename windows also show them.
        let r = app.run(cmd, p);
        match (temp::<Pop>(ctx, POP).unwrap_or_default(), r) {
            (Pop::New(mut f), Err(e)) => {
                f.error = e;
                set_temp(ctx, POP, Pop::New(f));
            }
            (Pop::Rename { from, to, folder, .. }, Err(e)) => set_temp(ctx, POP, Pop::Rename { from, to, folder, error: e }),
            (pop @ (Pop::New(_) | Pop::Rename { .. }), Ok(v)) => {
                let (mut folder, assign, renamed) = match pop {
                    Pop::New(f) => (f.folder, f.assign, None),
                    Pop::Rename { from, folder, .. } => (folder, None, Some(from)),
                    _ => (false, None, None),
                };
                if let Some(n) = v.get("name").and_then(Value::as_str) {
                    // A Plot dialog waiting for the manager follows its table's new name. The
                    // drawing's table is the one a name both hold plots with: a folder rename that
                    // leaves a table of the old name keeps Plot on it.
                    let gone = |f: &String| !folder || app.session.doc().is_ok_and(|d| cadcraft_doc::plot_style_table(d, f).is_none());
                    if let Some(from) = renamed.filter(gone) {
                        crate::managers::rename_plot_style_table(ctx, &from, n);
                    }
                    match assign {
                        // The layout takes a copy of a folder table: the manager then shows the
                        // drawing's copy, the one the layout plots with and edits must reach.
                        Some(Assign::Page(layout)) => {
                            if app.run("pagesetup", json!({ "layout": layout, "plotStyleTable": n })).is_ok() {
                                folder = false;
                            }
                        }
                        Some(Assign::PlotDialog) => crate::managers::set_plot_style_table(ctx, n),
                        None => {}
                    }
                    set_temp(ctx, "pstyle_sel", n.to_string());
                    set_temp(ctx, "pstyle_where", if folder { FOLDER } else { DRAWING }.to_string());
                }
                set_temp(ctx, POP, Pop::None);
            }
            (Pop::Delete { .. }, _) => set_temp(ctx, POP, Pop::None),
            _ => {}
        }
    }
}

/// The New, Rename or Delete window over the manager; returns the command its button runs.
fn pop_window(app: &mut CadApp, ctx: &egui::Context) -> Action {
    let pop = temp::<Pop>(ctx, POP).unwrap_or_default();
    if matches!(pop, Pop::None) {
        return None;
    }
    let t = Tokens::get();
    let names = app.session.doc().map(cadcraft_doc::plot_style_table_names).unwrap_or_default();
    let kinds: Vec<(String, bool)> = app
        .session
        .doc()
        .map(|d| names.iter().filter_map(|n| cadcraft_doc::plot_style_table(d, n)).map(|x| (x.name.clone(), !x.is_color_dependent())).collect())
        .unwrap_or_default();
    let has_folder = cadcraft_engine::cmd::plotstyle_folder::location().is_some();
    let mut action: Action = None;
    let mut next = pop.clone();
    let mut close = false;
    let size = vec2(96.0, 22.0);
    let error = |ui: &mut egui::Ui, e: &str| {
        if !e.is_empty() {
            ui.label(RichText::new(e).color(ui.visuals().error_fg_color));
        }
    };
    crate::modal::instant(ctx, egui::Id::unique("cc_pstyle_pop")).show(ctx, |ui| {
        ui.set_width(440.0);
        match &mut next {
            Pop::None => {}
            Pop::New(f) => {
                ui.label(RichText::new(crate::tl!("New plot style table")).strong());
                ui.add_space(6.0);
                egui::Grid::new("pstyle_new_grid").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    let l = ui.label(crate::tl!("Name"));
                    let r = ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(240.0).hint_text("studio")).labelled_by(l.id);
                    if !f.focused {
                        r.request_focus();
                        f.focused = true;
                    }
                    ui.end_row();
                    ui.label(crate::tl!("Type"));
                    ui.vertical(|ui| {
                        if ui.radio_value(&mut f.named, false, crate::tl!("Color-dependent (.ctb): a style for each color")).changed()
                            | ui.radio_value(&mut f.named, true, crate::tl!("Named (.stb): styles that layers and objects name")).changed()
                        {
                            f.from.clear();
                            f.from_where = None;
                        }
                    });
                    ui.end_row();
                    let from_label = ui.label(crate::tl!("Start from"));
                    let empty = crate::tl!("No table: object properties").to_string();
                    let shown = if f.from.is_empty() { empty.clone() } else { f.from.clone() };
                    let from = egui::ComboBox::from_id_salt("pstyle_new_from").selected_text(shown).width(240.0).show_ui(ui, |ui| {
                        if ui.selectable_label(f.from.is_empty(), &empty).clicked() {
                            f.from.clear();
                            f.from_where = None;
                        }
                        for (n, named) in &kinds {
                            if *named == f.named && ui.selectable_label(f.from.eq_ignore_ascii_case(n), n).clicked() {
                                f.from = n.clone();
                                f.from_where = None;
                            }
                        }
                    });
                    from.response.labelled_by(from_label.id);
                    ui.end_row();
                    let l = ui.label(crate::tl!("Description"));
                    ui.add(egui::TextEdit::singleline(&mut f.description).desired_width(240.0)).labelled_by(l.id);
                    ui.end_row();
                    ui.label(crate::tl!("Save in"));
                    ui.vertical(|ui| {
                        ui.add_enabled_ui(has_folder, |ui| {
                            ui.radio_value(&mut f.folder, true, crate::tl!("Plot styles folder: every drawing can use it"));
                        });
                        ui.radio_value(&mut f.folder, false, crate::tl!("This drawing only"));
                    });
                    ui.end_row();
                });
                error(ui, &f.error);
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), size.y), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = !f.name.trim().is_empty();
                    let create = ui.add_enabled(ready, egui::Button::new(RichText::new(crate::tl!("Create")).color(t.text)).fill(t.accent).min_size(size));
                    let enter = ready && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if create.clicked() || enter {
                        let mut p = json!({
                            "action": "new",
                            "name": f.name.trim(),
                            "kind": if f.named { "named" } else { "colorDependent" },
                            "description": f.description.trim(),
                            "where": if f.folder && has_folder { "folder" } else { "drawing" },
                        });
                        if f.assign.is_some() {
                            // The table is used at once: a folder table can't take a name the
                            // drawing holds, as the drawing's table is the one used.
                            p["freeInDrawing"] = json!(true);
                        }
                        if !f.from.is_empty() {
                            p["from"] = json!(f.from);
                            if let Some(w) = f.from_where {
                                p["fromWhere"] = json!(w);
                            }
                        }
                        f.error.clear();
                        action = Some(("stylesmanager", p));
                    }
                    if ui.add(egui::Button::new(crate::tl!("Cancel")).min_size(size)).clicked() {
                        close = true;
                    }
                });
            }
            Pop::Rename { from, to, folder, error: e } => {
                ui.label(RichText::new(crate::tf!("Rename {name}", name = from.as_str())).strong());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let l = ui.label(crate::tl!("New name"));
                    let r = ui.add(egui::TextEdit::singleline(to).desired_width(260.0)).labelled_by(l.id);
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                });
                let what = if *folder {
                    crate::tl!("Only the file is renamed: drawings that keep a copy of the table keep its old name.")
                } else {
                    crate::tl!("This drawing's layouts that use the table follow the new name.")
                };
                ui.label(RichText::new(what).color(t.text_dim));
                error(ui, e);
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), size.y), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = !to.trim().is_empty();
                    let ok = ui.add_enabled(ready, egui::Button::new(RichText::new(crate::tl!("Rename")).color(t.text)).fill(t.accent).min_size(size));
                    if ok.clicked() || (ready && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        e.clear();
                        let place = if *folder { FOLDER } else { DRAWING };
                        let mut p = json!({ "action": "rename", "name": from, "to": to.trim(), "where": place });
                        // The Plot dialog waiting for the manager follows its folder table's new name,
                        // which must not be one the drawing holds. It stays on a drawing's table of
                        // the old name, and the folder rename then doesn't concern it.
                        let drawing_holds_it = app.session.doc().is_ok_and(|d| d.plot_style_tables.iter().any(|t| t.name.eq_ignore_ascii_case(from.trim())));
                        let for_plot = *folder
                            && !drawing_holds_it
                            && app.ui.dialog.as_deref() == Some("stylesmanager:plot")
                            && crate::managers::plot_dialog_table(ctx).is_some_and(|t| t.trim().eq_ignore_ascii_case(from.trim()));
                        if for_plot {
                            p["freeInDrawing"] = json!(true);
                        }
                        action = Some(("stylesmanager", p));
                    }
                    if ui.add(egui::Button::new(crate::tl!("Cancel")).min_size(size)).clicked() {
                        close = true;
                    }
                });
            }
            Pop::Delete { name, folder } => {
                ui.label(RichText::new(crate::tf!("Delete {name}?", name = name.as_str())).strong());
                ui.add_space(4.0);
                let what = if *folder {
                    crate::tl!("The file is removed from the plot styles folder. Undo doesn't bring it back. Drawings that keep a copy of the table still plot with it.")
                } else {
                    crate::tl!("The table is removed from this drawing. Undo brings it back.")
                };
                ui.label(RichText::new(what).color(t.text_dim));
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), size.y), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::tl!("Delete")).color(t.text)).fill(t.accent).min_size(size)).clicked() {
                        action = Some(("stylesmanager", json!({ "action": "delete", "name": name, "where": if *folder { "folder" } else { "drawing" } })));
                    }
                    if ui.add(egui::Button::new(crate::tl!("Cancel")).min_size(size)).clicked() {
                        close = true;
                    }
                });
            }
        }
        if crate::framework::escape_pressed(ui.ctx()) {
            close = true;
        }
    });
    set_temp(ctx, POP, if close { Pop::None } else { next });
    action
}

// Column widths are stored by egui and remain editable independently for CTB and STB.
const DEFAULT_WIDTHS: [f32; 7] = [150.0, 190.0, 125.0, 110.0, 190.0, 190.0, 90.0];
const MIN_WIDTH: f32 = 25.0;
const COLUMN_GAP: f32 = 8.0;
const CELL_PADDING: f32 = 7.0;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ColumnWidths {
    widths: [f32; 7],
    manual: [bool; 7],
}
impl Default for ColumnWidths {
    fn default() -> Self {
        Self { widths: DEFAULT_WIDTHS, manual: [false; 7] }
    }
}

fn column_state(ctx: &egui::Context, named: bool) -> (egui::Id, ColumnWidths) {
    let id = egui::Id::unique(if named { "pstyle_columns_stb" } else { "pstyle_columns_ctb" });
    let state = ctx.data_mut(|d| d.get_persisted::<ColumnWidths>(id)).unwrap_or_default();
    (id, state)
}

// Keep manual widths; automatic columns use measured content, without filling spare space.
fn displayed_widths(state: &ColumnWidths, count: usize, fitted: &[f32; 7]) -> [f32; 7] {
    let mut widths = state.widths;
    for i in 0..count {
        widths[i] = if state.manual[i] { state.widths[i] } else { fitted[i] }.max(MIN_WIDTH);
    }
    widths
}

fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), crate::theme::body(), egui::Color32::WHITE).size().x
}

// An ACI index is used only when an actual entity resolves to that exact index.
// RGB colours remain RGB: no nearest-index approximation.
fn drawing_colors(d: &Drawing) -> (BTreeSet<u8>, BTreeSet<String>) {
    fn resolved(d: &Drawing, e: &Entity, inherited_layer: Option<&str>, inherited_block: Color) -> Color {
        let layer_name = if e.common.layer == "0" { inherited_layer.unwrap_or(&e.common.layer) } else { &e.common.layer };
        let layer_color = d.layer(layer_name).map(|l| l.color).unwrap_or(Color::Index(7));
        match e.common.color {
            Color::ByLayer => layer_color,
            Color::ByBlock => inherited_block,
            color => color,
        }
    }
    struct VisitState {
        used: BTreeSet<u8>,
        rgb: BTreeSet<String>,
        stack: Vec<String>,
        visited: HashSet<(String, String, String)>,
    }
    impl VisitState {
        fn record(&mut self, color: Color) {
            match color {
                Color::Index(i) if i > 0 => {
                    self.used.insert(i);
                }
                Color::True(rgb) => {
                    self.rgb.insert(rgb.hex().to_ascii_uppercase());
                }
                _ => {}
            }
        }
    }
    fn visit(d: &Drawing, e: &Entity, inherited_layer: Option<&str>, inherited_block: Color, state: &mut VisitState, depth: usize) {
        if depth > 64 {
            return;
        }
        let layer_name = if e.common.layer == "0" { inherited_layer.unwrap_or(&e.common.layer) } else { &e.common.layer };
        let color = resolved(d, e, inherited_layer, inherited_block);
        match &e.kind {
            EntityKind::Insert(insert) => {
                // An INSERT is a container; only its instantiated geometry and attributes count.
                if let Some(block) = d.block(&insert.block)
                    && !state.stack.iter().any(|name| name.eq_ignore_ascii_case(&insert.block))
                {
                    // Repeated instances with the same effective layer and colour have
                    // identical block-definition colours. Attributes are still checked below.
                    let context = (insert.block.to_ascii_lowercase(), layer_name.to_ascii_lowercase(), format!("{color:?}"));
                    if state.visited.insert(context) {
                        state.stack.push(insert.block.clone());
                        for child in block.entities.iter() {
                            // Layer 0 and ByBlock inherit the insertion context.
                            visit(d, child, Some(layer_name), color, state, depth + 1);
                        }
                        state.stack.pop();
                    }
                }
                // Attribute instances can override their definition's colour and layer.
                for attr in &insert.attribs {
                    if attr.invisible {
                        continue;
                    }
                    let attr_layer = attr.props.layer.as_deref().unwrap_or(layer_name);
                    let attr_color = attr.props.color.unwrap_or(Color::ByBlock);
                    let effective = match attr_color {
                        Color::ByLayer => d.layer(attr_layer).map(|l| l.color).unwrap_or(Color::Index(7)),
                        Color::ByBlock => color,
                        c => c,
                    };
                    state.record(effective);
                }
            }
            EntityKind::AttDef(_) => {} // Definitions do not draw as independent objects.
            _ => {
                state.record(color);
            }
        }
    }
    let mut state = VisitState { used: BTreeSet::new(), rgb: BTreeSet::new(), stack: Vec::new(), visited: HashSet::new() };
    for e in d.model.iter() {
        visit(d, e, None, Color::Index(7), &mut state, 0);
    }
    for layout in &d.layouts {
        for e in layout.entities.iter() {
            visit(d, e, None, Color::Index(7), &mut state, 0);
        }
    }
    (state.used, state.rgb)
}

fn style_aci(name: &str) -> Option<u8> {
    name.strip_prefix("Color_").and_then(|s| s.parse::<u8>().ok()).filter(|i| *i > 0)
}

// Clip content to the cell: even a 25-pixel column must not displace its neighbour.
pub(crate) fn cell(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) -> egui::Rect {
    // Reserve the exact footprint in the parent before laying out any controls.
    // A child widget may request more space, but cannot move subsequent columns.
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child.add_space(CELL_PADDING.min((width - 1.0).max(0.0)));
    add(&mut child);
    rect
}

// Draw the handle on the actual right border, not after the heading text.
fn resize_handle(ui: &mut egui::Ui, rect: egui::Rect, index: usize, width: f32, columns: &mut ColumnWidths, fit: f32) {
    if let Some(next) = resized_width(ui, rect, ui.scope_id().with(("pstyle_resize", index)), width, fit) {
        columns.widths[index] = next;
        columns.manual[index] = true;
    }
}

pub(crate) fn resized_width(ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id, width: f32, fit: f32) -> Option<f32> {
    let x = rect.right();
    let hit = egui::Rect::from_min_max(egui::pos2(x - 4.0, rect.top()), egui::pos2(x + 4.0, rect.bottom()));
    let response = ui
        .interact(hit, id, egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text(crate::tl!("Drag to resize; double-click to fit"));
    ui.painter().vline(x, rect.y_range(), egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
    if response.double_clicked() {
        Some(fit.max(MIN_WIDTH))
    } else if response.dragged() {
        Some((width + response.drag_delta().x).max(MIN_WIDTH))
    } else {
        None
    }
}

#[derive(Clone, Default)]
struct TableUiState {
    only_used: bool,
    table: String,
    selected: BTreeSet<String>,
    sort: Option<(usize, bool)>,
    secondary: Option<(usize, bool)>,
    // Sorting is a snapshot: editing a value must not move its widget mid-interaction.
    displayed_order: Vec<String>,
    applied_sort: Option<(Option<(usize, bool)>, Option<(usize, bool)>)>,
}

fn aci_swatch(index: usize) -> egui::Color32 {
    let c = aci_rgb(index.min(255) as u8);
    egui::Color32::from_rgb(c.0, c.1, c.2)
}

fn swatch_at(ui: &egui::Ui, rect: egui::Rect, color: egui::Color32) {
    ui.painter().rect_filled(rect, 1.0, color);
    ui.painter().rect_stroke(rect, 1.0, egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.fg_stroke.color), egui::StrokeKind::Inside);
}

fn swatch(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 1.0, color);
    ui.painter().rect_stroke(rect, 1.0, egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.fg_stroke.color), egui::StrokeKind::Inside);
}

fn content(app: &mut CadApp, ui: &mut egui::Ui) -> Action {
    let context = ui.ctx().clone();
    let ctx = &context;
    let t = Tokens::get();
    let Ok(d) = app.session.doc() else {
        ui.label(crate::tl!("Open a drawing first."));
        return None;
    };
    // Read the folder again every 2 s while the window is open, so a file added, removed or
    // edited outside CADCraft shows without closing it.
    let now = crate::now_ms();
    match temp::<f64>(ctx, "pstyle_read_at") {
        Some(at) if now - at < FOLDER_READ_MS => {}
        Some(_) => {
            cadcraft_engine::cmd::plotstyle_folder::reload();
            set_temp(ctx, "pstyle_read_at", now);
        }
        // Opening the window has just read it.
        None => set_temp(ctx, "pstyle_read_at", now),
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(FOLDER_READ_MS as u64));
    let names = cadcraft_doc::plot_style_table_names(d);
    let space = app.session.layout_space();
    let layout = space.layout().and_then(|n| d.layout(n).map(|l| (n.to_string(), l.page.plot_style_table.clone(), l.page.show_plot_styles)));
    // In Model, the table Model remembers (its only page setting).
    let model_table = layout.is_none().then(|| d.model_page.as_ref().map(|m| m.plot_style_table.trim().to_string()).unwrap_or_default());
    // One entry per table and place: a name the drawing and the folder both have is listed twice.
    let entries: Vec<(String, &'static str)> = names
        .iter()
        .flat_map(|n| {
            let mut v = Vec::new();
            if d.plot_style_tables.iter().any(|x| x.name.eq_ignore_ascii_case(n)) {
                v.push((n.clone(), DRAWING));
            }
            if cadcraft_doc::plot_style_folder_table(n).is_some() {
                v.push((n.clone(), FOLDER));
            }
            if v.is_empty() {
                v.push((n.clone(), BUILTIN));
            }
            v
        })
        .collect();
    let wanted = temp::<String>(ctx, "pstyle_sel")
        .filter(|s| names.iter().any(|n| n.eq_ignore_ascii_case(s)))
        .or_else(|| layout.as_ref().map(|l| l.1.clone()).or_else(|| model_table.clone()).filter(|n| names.iter().any(|x| x.eq_ignore_ascii_case(n))))
        .or_else(|| names.first().cloned())
        .unwrap_or_default();
    let wanted_place = temp::<String>(ctx, "pstyle_where").unwrap_or_default();
    let (mut sel, mut place) = entries
        .iter()
        .find(|(n, w)| n.eq_ignore_ascii_case(&wanted) && *w == wanted_place)
        .or_else(|| entries.iter().find(|(n, _)| n.eq_ignore_ascii_case(&wanted)))
        .cloned()
        .unwrap_or((wanted, BUILTIN));
    let table = match place {
        DRAWING => d.plot_style_tables.iter().find(|x| x.name.eq_ignore_ascii_case(&sel)).cloned(),
        FOLDER => cadcraft_doc::plot_style_folder_table(&sel),
        _ => cadcraft_doc::plot_style_table(d, &sel),
    };
    let in_drawing = place == DRAWING;
    let in_folder = place == FOLDER;
    let also_in_folder = in_drawing && cadcraft_doc::plot_style_folder_table(&sel).is_some();
    let folder = cadcraft_engine::cmd::plotstyle_folder::location();
    let warnings = cadcraft_engine::cmd::plotstyle_folder::warnings();
    let source = |w: &str| match w {
        DRAWING => crate::tl!("drawing"),
        FOLDER => crate::tl!("folder"),
        _ => crate::tl!("built-in"),
    };
    // The description being typed belongs to one entry: a drawing table and a folder table can
    // share a name, so the draft is kept with both.
    let (shown_sel, shown_place) = (sel.clone(), place);
    let mut description = temp::<(String, String, String)>(ctx, "pstyle_desc")
        .filter(|(n, w, _)| n.eq_ignore_ascii_case(&sel) && *w == place)
        .map(|(_, _, v)| v)
        .unwrap_or_else(|| table.as_ref().map(|x| x.description.clone()).unwrap_or_default());
    let busy = !matches!(temp::<Pop>(ctx, POP).unwrap_or_default(), Pop::None);
    let linetypes: Vec<String> =
        d.linetypes.iter().map(|l| l.name.clone()).filter(|n| !n.eq_ignore_ascii_case("ByLayer") && !n.eq_ignore_ascii_case("ByBlock")).collect();
    let mut new_style = temp::<String>(ctx, "pstyle_new").unwrap_or_default();
    let mut open_folder: Option<String> = None;
    let mut action: Action = None;
    let mut state = temp::<TableUiState>(ctx, "pstyle_ui_state").unwrap_or_default();
    let mut edits = Vec::new();
    let set = |table: &str, style: Value| ("stylesmanager", json!({"action":"set","name":table,"style":style}));
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            let table_label = ui.label(crate::tl!("Plot style table"));
            let shown = format!("{sel}  ({})", source(place));
            let picker = egui::ComboBox::from_id_salt("pstyle_table").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                for (n, w) in &entries {
                    let on = n.eq_ignore_ascii_case(&sel) && *w == place;
                    if ui.selectable_label(on, format!("{n}  ({})", source(w))).clicked() {
                        sel = n.clone();
                        place = w;
                    }
                }
            });
            picker.response.labelled_by(table_label.id);
            let named_sel = table.as_ref().is_some_and(|x| !x.is_color_dependent());
            for (label,named) in [("+CTB",false),("+STB",true)] {
                if ui.add_enabled(!busy,egui::Button::new(label)).clicked(){
                    set_temp(ctx,POP,Pop::New(NewForm{named,folder:folder.is_some(),..NewForm::default()}));
                }
            }
            if ui.add_enabled(!busy, egui::Button::new(crate::tl!("New..."))).clicked() {
                set_temp(
                    ctx,
                    POP,
                    Pop::New(NewForm { named: named_sel, from: sel.clone(), from_where: (place != BUILTIN).then_some(place), folder: folder.is_some(), ..NewForm::default() }),
                );
            }
            if ui.add_enabled(!busy && (in_folder || in_drawing), egui::Button::new(crate::tl!("Rename..."))).clicked() {
                set_temp(ctx, POP, Pop::Rename { from: sel.clone(), to: sel.clone(), folder: in_folder, error: String::new() });
            }
            if ui.add_enabled(!busy && (in_folder || in_drawing), egui::Button::new(crate::tl!("Delete..."))).clicked() {
                set_temp(ctx, POP, Pop::Delete { name: sel.clone(), folder: in_folder });
            }
        });
        let where_text = if in_folder {
            crate::tl!("Saved in the plot styles folder. A layout that chooses it takes a copy into the drawing; later changes to the file don't reach that copy.")
        } else if also_in_folder {
            crate::tl!("Kept in this drawing, which plots with it. The plot styles folder has a file of the same name, listed apart.")
        } else if in_drawing {
            crate::tl!("Kept in this drawing only.")
        } else {
            crate::tl!("A built-in table: editing it keeps an edited copy in the drawing.")
        };
        ui.label(RichText::new(where_text).color(t.text_dim));
        ui.horizontal_wrapped(|ui| {
            let l = ui.label(crate::tl!("Description"));
            let r = ui.add_enabled(table.is_some(), egui::TextEdit::singleline(&mut description).desired_width(420.0)).labelled_by(l.id);
            let done = r.lost_focus() && table.as_ref().is_some_and(|x| x.description != description);
            if done {
                action = Some(("stylesmanager", json!({ "action": "set", "name": sel, "description": description })));
            }
        });
        if let Some((name, current, show)) = &layout {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(crate::tf!(
                        "Layout {name}: {table}",
                        name = name,
                        table = if current.is_empty() { crate::i18n::t("None") } else { current.as_str() }
                    ))
                    .color(t.text_dim),
                );
                if ui.add_enabled(!current.eq_ignore_ascii_case(&sel), egui::Button::new(crate::tl!("Use for this layout"))).clicked() {
                    action = Some(("pagesetup", json!({ "layout": name, "plotStyleTable": sel })));
                }
                let mut s = *show;
                if ui.checkbox(&mut s, crate::tl!("Display plot styles")).changed() {
                    action = Some(("pagesetup", json!({ "layout": name, "displayPlotStyles": s })));
                }
            });
        }
        if let Some(current) = &model_table {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(crate::tf!("Model: {table}", table = if current.is_empty() { crate::i18n::t("None") } else { current.as_str() }))
                        .color(t.text_dim),
                );
                if ui.add_enabled(!current.eq_ignore_ascii_case(&sel), egui::Button::new(crate::tl!("Use for Model"))).clicked() {
                    action = Some(("pagesetup", json!({ "layout": "Model", "plotStyleTable": sel })));
                }
            });
        }
        ui.separator();
        let Some(table) = &table else {
            ui.label(crate::tl!("No plot style tables."));
            return;
        };
        if !state.table.eq_ignore_ascii_case(&sel) {
            state = TableUiState { table: sel.clone(), ..Default::default() };
        }
        let named = !table.is_color_dependent();
        if !named {
            ui.checkbox(&mut state.only_used, crate::tl!("Show only colors used in the current drawing"))
                .on_hover_text(crate::tl!("Hides the plot styles of colors no object uses. Their settings stay in the table."));
        }
        let (indexed, rgb_names) = if named { Default::default() } else { drawing_colors(d) };
        let is_used = |name: &str| style_aci(name).is_some_and(|i| indexed.contains(&i)) || rgb_names.contains(name);
        let additional: Vec<_> = rgb_names
            .iter()
            .filter(|name| table.by_name(name).is_none())
            .filter_map(|name| Rgb::parse_hex(name))
            .map(|rgb| table.new_rgb_style(rgb))
            .collect();
        let split = if named { table.styles.len() } else { cadcraft_doc::CTB_STYLES.min(table.styles.len()) };
        let (indexed_rows, saved_rgb) = table.styles.split_at(split);
        let mut rows: Vec<_> = saved_rgb.iter().chain(&additional).chain(indexed_rows).collect();
        if !named && state.only_used {
            rows.retain(|style| is_used(&style.name));
        }
        macro_rules! sort_key {
            ($style:expr, $col:expr) => {
                match $col {
                    0 if !named => style_aci(&$style.name).map_or_else(|| $style.name.clone(), |i| format!("Color_{i:03}")),
                    0 => $style.name.to_lowercase(),
                    1 => $style.color.map(|c| c.hex()).unwrap_or_default(),
                    2 => format!("{}", u8::from($style.grayscale)),
                    3 => format!("{:03}", $style.screening),
                    4 => $style.linetype.clone().unwrap_or_default().to_lowercase(),
                    5 => format!("{:05}", $style.lineweight.unwrap_or(0)),
                    6 => format!("{}", u8::from(is_used(&$style.name))),
                    _ => $style.name.to_lowercase(),
                }
            };
        }
        // Re-sort only when the sorting choice or the set of styles changes.
        // Applying an edit can change a sorting key, but must not reposition the
        // active DragValue/TextEdit widget before the user finishes interacting.
        let sort_config = (state.sort, state.secondary);
        let row_names: BTreeSet<_> = rows.iter().map(|st| st.name.as_str()).collect();
        let saved_names: BTreeSet<_> = state.displayed_order.iter().map(String::as_str).collect();
        if state.applied_sort != Some(sort_config) || row_names != saved_names {
            if let Some((col, descending)) = state.sort {
                rows.sort_by(|a, b| {
                    let mut cmp = sort_key!(a, col).cmp(&sort_key!(b, col));
                    if descending {
                        cmp = cmp.reverse();
                    }
                    if cmp == std::cmp::Ordering::Equal
                        && let Some((second, reverse)) = state.secondary
                    {
                        cmp = sort_key!(a, second).cmp(&sort_key!(b, second));
                        if reverse {
                            cmp = cmp.reverse();
                        }
                    }
                    cmp
                });
            }
            state.displayed_order = rows.iter().map(|st| st.name.clone()).collect();
            state.applied_sort = Some(sort_config);
        } else {
            let positions: BTreeMap<&str, usize> = state.displayed_order.iter().enumerate().map(|(index, name)| (name.as_str(), index)).collect();
            rows.sort_by_key(|st| positions.get(st.name.as_str()).copied().unwrap_or(usize::MAX));
        }
        // Remove names deleted from the table so a later batch edit cannot recreate them.
        let current_names: BTreeSet<String> = table.styles.iter().chain(&additional).map(|st| st.name.clone()).collect();
        state.selected.retain(|name| current_names.contains(name));
        let count = 7;
        let (state_id, mut columns) = column_state(ctx, named);
        let fit_requested = ui.button(crate::tl!("Fit columns")).clicked();

        let headings = [
            crate::tl!("Plot style"),
            crate::tl!("Color"),
            crate::tl!("Grayscale"),
            crate::tl!("Screening"),
            crate::tl!("Linetype"),
            crate::tl!("Lineweight"),
            if named { crate::tl!("Remove") } else { crate::tl!("Used") },
        ];
        let mut fitted = [MIN_WIDTH; 7];
        for i in 0..count {
            fitted[i] = text_width(ui, headings[i]) + 26.0;
        }
        for st in &rows {
            fitted[0] = fitted[0].max(text_width(ui, &st.name) + 40.0);
            fitted[1] = fitted[1].max(text_width(ui, &st.color.map(|c| c.hex()).unwrap_or_else(|| crate::tl!("Object").to_owned())) + 42.0);
            fitted[3] = fitted[3].max(text_width(ui, &format!("{} %", st.screening)) + 28.0);
            fitted[4] = fitted[4].max(text_width(ui, st.linetype.as_deref().unwrap_or(crate::tl!("Default"))) + 42.0);
            let lw = st.lineweight.map(|w| format!("{:.2} mm", f64::from(w) / 100.0)).unwrap_or_else(|| crate::tl!("Default").to_owned());
            fitted[5] = fitted[5].max(text_width(ui, &lw) + 42.0);
        }
        for name in &linetypes {
            fitted[4] = fitted[4].max(text_width(ui, name) + 42.0);
        }
        for mm in LINEWEIGHTS {
            fitted[5] = fitted[5].max(text_width(ui, &format!("{mm:.2} mm")) + 42.0);
        }
        if fit_requested {
            columns.manual = [false; 7];
        }
        let mut widths = displayed_widths(&columns, count, &fitted);
        let spare = ui.available_width() - widths.iter().sum::<f32>() - COLUMN_GAP * count as f32 - 54.0;
        let automatic = columns.manual.iter().filter(|manual| !**manual).count();
        if spare > 0.0 && automatic > 0 {
            for (width, manual) in widths.iter_mut().zip(columns.manual) {
                if !manual { *width += spare / automatic as f32; }
            }
        }
        let total_width = widths[..count].iter().sum::<f32>() + COLUMN_GAP * count as f32;
        ui.label(format!("{} {}", state.selected.len(), crate::tl!("styles selected")));
        let height = (ui.available_height() - if named { 126.0 } else { 80.0 }).max(120.0);
        // One scrollable grid: a single horizontal coordinate system for headers and rows.
        // The selection checkboxes share the same vertical scroll as their data rows.
        egui::ScrollArea::horizontal().id_salt("pstyle_horizontal").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_min_width(total_width + 36.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = COLUMN_GAP;
                let all = !rows.is_empty() && rows.iter().all(|s| state.selected.contains(&s.name));
                let mut check = all;
                if ui
                    .add_sized([24.0, 24.0], egui::Checkbox::without_text(&mut check))
                    .accessible_name(crate::tl!("Select all displayed styles"))
                    .on_hover_text(crate::tl!("Select all displayed styles"))
                    .changed()
                {
                    for st in &rows {
                        if check {
                            state.selected.insert(st.name.clone());
                        } else {
                            state.selected.remove(&st.name);
                        }
                    }
                }
                for i in 0..count {
                    let label = if let Some((col, desc)) = state.sort {
                        if col == i { format!("{} {}", headings[i], if desc { "▼" } else { "▲" }) } else { headings[i].to_owned() }
                    } else {
                        headings[i].to_owned()
                    };
                    let rect = cell(ui, widths[i], |ui| {
                        if ui.add(egui::Label::new(RichText::new(label).strong()).sense(egui::Sense::click()).truncate()).clicked() {
                            let next = match state.sort {
                                Some((c, false)) if c == i => Some((i, true)),
                                Some((c, true)) if c == i => None,
                                _ => Some((i, false)),
                            };
                            if ui.input(|input| input.modifiers.shift) {
                                state.secondary = next;
                            } else {
                                state.sort = next;
                                state.secondary = None;
                            }
                        }
                        if i == 4 {
                            ui.label("?").on_hover_text(crate::tl!("Use object linetype"));
                        }
                        if i == 5 {
                            ui.label("?").on_hover_text(crate::tl!("Use object lineweight"));
                        }
                    });
                    resize_handle(ui, rect, i, widths[i], &mut columns, fitted[i]);
                }
            });
            egui::ScrollArea::vertical().id_salt("pstyle_rows_vertical").max_height(height - 30.0).auto_shrink([false, false]).show(ui, |ui| {
                for st in &rows {
                    ui.push_id((&table.name, &st.name), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = COLUMN_GAP;
                            let mut checked = state.selected.contains(&st.name);
                            if ui.add_sized([24.0, 24.0], egui::Checkbox::without_text(&mut checked)).accessible_name(&st.name).changed() {
                                if checked {
                                    state.selected.insert(st.name.clone());
                                } else {
                                    state.selected.remove(&st.name);
                                }
                            }
                            let targets: Vec<_> =
                                if state.selected.contains(&st.name) { state.selected.iter().cloned().collect() } else { vec![st.name.clone()] };
                            let mut edit = |key: &str, value: Value| {
                                for name in &targets {
                                    edits.push(set(&table.name, json!({ "name": name, (key): value })));
                                }
                            };
                            cell(ui, widths[0], |ui| {
                                let index = style_aci(&st.name).map(usize::from).unwrap_or(7);
                                let rgb = st.name.strip_prefix('#').and_then(Rgb::parse_hex).filter(|_| !named);
                                swatch(ui, rgb.map(|c| egui::Color32::from_rgb(c.0, c.1, c.2)).unwrap_or_else(|| aci_swatch(index)));
                                ui.add(egui::Label::new(&st.name).truncate());
                            });
                            cell(ui, widths[1], |ui| {
                                let current = st.color.map(Color::True).unwrap_or(Color::Index(7));
                                let id = ui.scope_id().with(("pstyle_color", &st.name));
                                let button_width = (widths[1] - CELL_PADDING * 2.0).max(12.0);
                                let (rect, response) = ui.allocate_exact_size(egui::vec2(button_width, 20.0), egui::Sense::click());
                                if response.hovered() {
                                    ui.painter().rect_filled(rect, 2.0, ui.visuals().widgets.hovered.bg_fill);
                                }
                                let index_rgb = style_aci(&st.name).map(aci_rgb).or_else(|| st.name.strip_prefix('#').and_then(Rgb::parse_hex));
                                let shown_rgb =
                                    st.color.or_else(|| (table.name.eq_ignore_ascii_case(cadcraft_doc::DEFAULT_CTB)).then_some(index_rgb).flatten());
                                if let Some(rgb) = shown_rgb {
                                    let square =
                                        egui::Rect::from_min_size(egui::pos2(rect.left() + 3.0, rect.center().y - 6.0), egui::vec2(12.0, 12.0));
                                    swatch_at(ui, square, egui::Color32::from_rgb(rgb.0, rgb.1, rgb.2));
                                    let text_rect = egui::Rect::from_min_max(egui::pos2(rect.left() + 20.0, rect.top()), rect.right_bottom());
                                    ui.painter().with_clip_rect(text_rect).text(
                                        text_rect.left_center(),
                                        egui::Align2::LEFT_CENTER,
                                        rgb.hex(),
                                        crate::theme::body(),
                                        ui.visuals().text_color(),
                                    );
                                } else {
                                    ui.painter().with_clip_rect(rect).text(
                                        rect.left_center(),
                                        egui::Align2::LEFT_CENTER,
                                        crate::tl!("Object"),
                                        crate::theme::body(),
                                        ui.visuals().text_color(),
                                    );
                                }
                                let response = response.accessible_name(format!("{} {}", headings[1], st.name)).on_hover_text(st.color.map(|c| format!("RGB : {}", c.hex())).unwrap_or_else(|| {
                                    index_rgb.map_or_else(
                                        || crate::tl!("Object color").to_owned(),
                                        |c| style_aci(&st.name).map_or_else(|| c.hex(), |i| format!("ACI : {i:03}")),
                                    )
                                }));
                                egui::Popup::from_toggle_button_response(&response)
                                    .id(id)
                                    .width(310.0)
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        // The popup must not inherit the clipped grid cell: the RGB
                                        // picker paints its gradient outside the cell's bounds.
                                        ui.set_clip_rect(ui.ctx().content_rect());
                                        if ui.button(crate::tl!("Object color")).clicked() {
                                            edit("color", Value::Null);
                                            ui.close();
                                        }
                                        if let Some(picked) = crate::layers::color_palette(ui, id, current, false) {
                                            let rgb = picked.resolve(Color::WHITE, Color::WHITE);
                                            edit("color", json!(rgb.hex()));
                                            ui.close();
                                        }
                                    });
                            });
                            cell(ui, widths[2], |ui| {
                                let mut gray = st.grayscale;
                                let name = format!("{} {}", crate::tl!("Print in grayscale"), st.name);
                                let checkbox = ui.checkbox(&mut gray, "").on_hover_text(&name);
                                checkbox.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, checkbox.enabled(), gray, &name));
                                if checkbox.changed() {
                                    edit("grayscale", json!(gray));
                                }
                            });
                            cell(ui, widths[3], |ui| {
                                let mut screen = st.screening.min(100);
                                ui.push_id(("pstyle_screening", &table.name, &st.name), |ui| {
                                    if ui.add(egui::DragValue::new(&mut screen).range(0..=100).suffix(" %")).accessible_name(format!("{} {}", headings[3], st.name)).changed() {
                                        edit("screening", json!(screen));
                                    }
                                });
                            });
                            cell(ui, widths[4], |ui| {
                                let lt = st.linetype.clone().unwrap_or_else(|| crate::tl!("Default").to_string());
                                egui::ComboBox::from_id_salt(("pstyle_lt", &st.name))
                                    .selected_text(lt)
                                    .width((widths[4] - 18.0).max(12.0))
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_label(st.linetype.is_none(), crate::tl!("Default")).clicked() {
                                            edit("linetype", Value::Null);
                                        }
                                        for n in &linetypes {
                                            if ui.selectable_label(st.linetype.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(n)), n).clicked() {
                                                edit("linetype", json!(n));
                                            }
                                        }
                                    }).response.accessible_name(format!("{} {}", headings[4], st.name));
                            });
                            cell(ui, widths[5], |ui| {
                                let lw = st
                                    .lineweight
                                    .map(|w| format!("{:.2} mm", f64::from(w) / 100.0))
                                    .unwrap_or_else(|| crate::tl!("Default").to_string());
                                egui::ComboBox::from_id_salt(("pstyle_lw", &st.name))
                                    .selected_text(lw)
                                    .width((widths[5] - 18.0).max(12.0))
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_label(st.lineweight.is_none(), crate::tl!("Default")).clicked() {
                                            edit("lineweight", Value::Null);
                                        }
                                        for mm in LINEWEIGHTS {
                                            let hundredths = (mm * 100.0).round() as u16;
                                            if ui.selectable_label(st.lineweight == Some(hundredths), format!("{mm:.2} mm")).clicked() {
                                                edit("lineweight", json!(mm));
                                            }
                                        }
                                    }).response.accessible_name(format!("{} {}", headings[5], st.name));
                            });
                            drop(edit);
                            if !named && (!st.name.starts_with('#') || table.by_name(&st.name).is_none()) {
                                cell(ui, widths[6], |ui| {
                                    if is_used(&st.name) {
                                        ui.label(crate::tl!("Yes")).on_hover_text(crate::tl!("Color used by at least one object"));
                                    }
                                });
                            }
                            if named {
                                cell(ui, widths[6], |ui| {
                                    let normal = st.name.eq_ignore_ascii_case(cadcraft_doc::NORMAL_STYLE);
                                    if ui.add_enabled(!normal, egui::Button::new(crate::tl!("Remove"))).clicked() {
                                        state.selected.remove(&st.name);
                                        edits.push(("stylesmanager", json!({ "action": "set", "name": table.name, "removeStyle": st.name })));
                                    }
                                });
                            }
                        });
                    });
                }
            });
        });
        ctx.data_mut(|d| d.insert_persisted(state_id, columns));
        if named {
            ui.separator();
            ui.horizontal(|ui| {
                let label = ui.label(crate::tl!("New style"));
                ui.add(egui::TextEdit::singleline(&mut new_style).desired_width(160.0)).labelled_by(label.id);
                if ui.add_enabled(!new_style.trim().is_empty(), egui::Button::new(crate::tl!("Add"))).clicked() {
                    edits.push(set(&table.name, json!({ "name": new_style.trim() })));
                    new_style.clear();
                }
            });
        }
        ui.separator();
        match &folder {
            Some(f) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::tl!("Plot styles folder:")).color(t.text_faint));
                    ui.add(egui::Label::new(RichText::new(f).color(t.text_faint).monospace()).selectable(true));
                });
                if app.services.open_folder.is_some() && ui.button(crate::tl!("Open folder")).clicked() {
                    open_folder = Some(f.clone());
                }
            }
            None => {
                ui.label(RichText::new(crate::tl!("There is no plot styles folder here: tables are kept in the drawing.")).color(t.text_faint));
            }
        }
        for w in &warnings {
            ui.label(RichText::new(crate::tf!("Skipped: {why}", why = w.as_str())).color(t.text_faint));
        }
    });
    set_temp(ctx, "pstyle_ui_state", state);
    for (cmd, mut params) in edits {
        if shown_place != BUILTIN {
            params["where"] = json!(shown_place);
        }
        if let Err(e) = app.run(cmd, params) {
            app.set_status(e);
            break;
        }
    }
    // A draft typed for the entry shown this frame stays with that entry; another one chosen
    // now starts from its own table's description next frame.
    if sel == shown_sel && place == shown_place {
        set_temp(ctx, "pstyle_desc", (sel.clone(), place.to_string(), description));
    } else {
        ctx.data_mut(|d| d.remove_temp::<(String, String, String)>(egui::Id::unique("pstyle_desc")));
    }
    set_temp(ctx, "pstyle_sel", sel);
    set_temp(ctx, "pstyle_where", place.to_string());
    // The grid's and the description's edits work on the selected entry's place.
    if place != BUILTIN
        && let Some(("stylesmanager", p)) = &mut action
        && p.get("action").and_then(Value::as_str) == Some("set")
    {
        p["where"] = json!(place);
    }
    set_temp(ctx, "pstyle_new", new_style);
    if let Some(dir) = open_folder
        && let Some(Err(e)) = app.services.open_folder.as_ref().map(|open| open(&dir))
    {
        app.set_status(crate::tf!("Can't open the plot styles folder: {why}", why = e.to_string()).to_string());
    }
    action
}

#[cfg(test)]
mod rgb_tests {
    use super::*;
    use cadcraft_color::{Color, Rgb};
    use cadcraft_doc::EntityKind;
    use cadcraft_doc::{Common, Line, Space};
    use cadcraft_geom::Vec3;

    #[test]
    fn exact_rgb_style_reaches_the_preview_and_export() {
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        for (x, rgb) in [(0., Rgb(52, 120, 182)), (20., Rgb(52, 120, 183))] {
            app.session
                .doc_mut()
                .unwrap()
                .add(
                    &Space::Model,
                    Common { color: Color::True(rgb), ..Default::default() },
                    EntityKind::Line(Line { a: Vec3::new(x, 0., 0.), b: Vec3::new(x + 10., 10., 0.) }),
                )
                .unwrap();
        }
        let (_, names) = drawing_colors(app.session.doc().unwrap());
        assert!(names.contains("#3478B6") && names.contains("#3478B7"));
        let table = cadcraft_doc::DEFAULT_CTB;
        use egui_kittest::kittest::Queryable;
        route(&mut app, "stylesmanager", &Value::Null).unwrap().unwrap();
        assert!(app.ui.docking.layout().contains(&crate::docking::Panel::PlotStyles));
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1600., 800.)).build_ui_state(
            |ui, app: &mut CadApp| {
                set_temp(ui.ctx(), "pstyle_sel", cadcraft_doc::DEFAULT_CTB.to_owned());
                panel(app, ui);
            },
            app,
        );
        h.get_by_label("Show only colors used in the current drawing").click();
        h.run();
        h.get_by_label("Print in grayscale #3478B6").click();
        h.run();
        let app = h.state_mut();
        let edited = cadcraft_doc::plot_style_table(app.session.doc().unwrap(), table).unwrap();
        assert!(edited.by_name("#3478B6").unwrap().grayscale);
        assert!(edited.by_name("#3478B7").is_none());
        app.run(
            "stylesmanager",
            json!({"action":"set","name":table,"style":{"name":"#3478B6","color":"#bf1460","grayscale":false,"lineweight":1.0}}),
        )
        .unwrap();
        let d = app.session.doc().unwrap();
        let preview = cadcraft_io::plotter::plot(d, &Space::Model, &json!({"output":"png","plotStyleTable":table,"resolution":100})).unwrap();
        assert!(image::load_from_memory(&preview).unwrap().into_rgb8().pixels().any(|p| p.0 == [191, 20, 96]));
        let pdf = cadcraft_io::plotter::plot(d, &Space::Model, &json!({"output":"pdf","plotStyleTable":table,"lineweights":true})).unwrap();
        let (printed, _) = cadcraft_io::pdf_read::read_json(&pdf, &json!({})).unwrap();
        let (_, colors) = drawing_colors(&printed);
        assert!(colors.contains("#BF1460") && colors.contains("#3478B7"), "{colors:?}");
        let bytes = cadcraft_io::plotter::plot(d, &Space::Model, &json!({"output":"svg","plotStyleTable":table})).unwrap();
        let svg = String::from_utf8(bytes).unwrap().to_lowercase();
        assert!(svg.contains("#bf1460") && svg.contains("#3478b7") && !svg.contains("#3478b6"), "{svg}");
        let layout = Space::Paper(d.layouts[0].name.clone());
        app.session
            .doc_mut()
            .unwrap()
            .add(
                &layout,
                Common { color: Color::True(Rgb(52, 120, 182)), ..Default::default() },
                EntityKind::Line(Line { a: Vec3::new(20., 20., 0.), b: Vec3::new(40., 40., 0.) }),
            )
            .unwrap();
        let bytes = cadcraft_io::plotter::plot(app.session.doc().unwrap(), &layout, &json!({"output":"svg","plotStyleTable":table})).unwrap();
        assert!(String::from_utf8(bytes).unwrap().to_lowercase().contains("#bf1460"));
        app.run("stylesmanager", json!({"action":"set","name":table,"removeStyle":"#3478b6"})).unwrap();
        let restored = cadcraft_doc::plot_style_table(app.session.doc().unwrap(), table).unwrap();
        assert_eq!(restored.styles.len(), cadcraft_doc::CTB_STYLES);
    }
}
