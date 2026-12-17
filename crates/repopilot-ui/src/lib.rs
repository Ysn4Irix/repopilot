pub mod state;
pub mod theme;

use std::path::Path;
use std::sync::mpsc;

use chrono::Utc;
use egui::{
    Align, CentralPanel, Context, Frame, Key, Layout, Margin, Modifiers, Panel, RichText,
    ScrollArea, Stroke, Vec2, Window,
};
use egui_extras::{Column, TableBuilder};
use repopilot_app::commands::{AppCommand, AppEvent};
use repopilot_app::inventory::{apply_user_flags, forget_checkout};
use repopilot_domain::checkout::{
    AppPreferences, ChangedFile, CheckoutKind, CheckoutRecord, ScanError, SortDir, SortKey,
    compare_checkouts, matches_filters,
};
use repopilot_domain::sync::SyncState;
use repopilot_strings as s;
use state::{
    DockTab, Screen, format_age, format_changed_status, format_sync_state, format_working_tree,
};
use theme::{MossTokens, ThemeMode, apply_theme};

#[derive(Debug)]
pub struct RepoPilotApp {
    cmd_tx: Option<mpsc::Sender<AppCommand>>,
    evt_rx: Option<mpsc::Receiver<AppEvent>>,
    prefs: AppPreferences,
    theme_mode: ThemeMode,
    screen: Screen,
    checkouts: Vec<CheckoutRecord>,
    scan_errors: Vec<ScanError>,
    is_scanning: bool,
    skipped_cycles: usize,
    selected_id: Option<String>,
    dock_open: bool,
    dock_tab: DockTab,
    loaded_changes_for: Option<String>,
    loaded_changes: Vec<ChangedFile>,
    root_input: String,
    exclusions_input: String,
    relocate_target_id: Option<String>,
    relocate_input: String,
    focus_search_requested: bool,
    status_note: String,
    last_error: Option<String>,
}

impl Default for RepoPilotApp {
    fn default() -> Self {
        Self::detached()
    }
}

impl RepoPilotApp {
    pub fn with_worker(cmd_tx: mpsc::Sender<AppCommand>, evt_rx: mpsc::Receiver<AppEvent>) -> Self {
        let _ = cmd_tx.send(AppCommand::LoadCached);
        Self {
            cmd_tx: Some(cmd_tx),
            evt_rx: Some(evt_rx),
            ..Self::detached()
        }
    }

    pub fn detached() -> Self {
        let prefs = AppPreferences::default();
        let exclusions_input = prefs.exclusions.join(", ");
        Self {
            cmd_tx: None,
            evt_rx: None,
            prefs,
            theme_mode: ThemeMode::Light,
            screen: Screen::Dashboard,
            checkouts: Vec::new(),
            scan_errors: Vec::new(),
            is_scanning: false,
            skipped_cycles: 0,
            selected_id: None,
            dock_open: true,
            dock_tab: DockTab::Detail,
            loaded_changes_for: None,
            loaded_changes: Vec::new(),
            root_input: String::new(),
            exclusions_input,
            relocate_target_id: None,
            relocate_input: String::new(),
            focus_search_requested: false,
            status_note: String::new(),
            last_error: None,
        }
    }

    fn send(&self, cmd: AppCommand) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    fn persist_prefs(&mut self) {
        self.prefs.dark_theme = self.theme_mode == ThemeMode::Dark;
        self.prefs.dock_open = self.dock_open;
        self.prefs.dock_tab = self.dock_tab.as_key().to_owned();
        apply_user_flags(&mut self.checkouts, &self.prefs);
        self.send(AppCommand::SavePreferences(self.prefs.clone()));
    }

    fn drain_events(&mut self, ctx: &Context) {
        let Some(rx) = &self.evt_rx else {
            return;
        };
        let events: Vec<AppEvent> = rx.try_iter().collect();
        for ev in events {
            match ev {
                AppEvent::CacheLoaded { prefs, checkouts } => {
                    self.prefs = prefs;
                    self.exclusions_input = self.prefs.exclusions.join(", ");
                    self.theme_mode = if self.prefs.dark_theme {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    };
                    apply_theme(ctx, self.theme_mode);
                    self.dock_open = self.prefs.dock_open;
                    self.dock_tab = DockTab::from_key(&self.prefs.dock_tab);
                    self.checkouts = checkouts;
                    if self.selected_id.is_none() {
                        self.selected_id = self.checkouts.first().map(|r| r.checkout_id.0.clone());
                    }
                }
                AppEvent::ScanStarted => {
                    self.is_scanning = true;
                    self.status_note = s::STATE_SCANNING_TITLE.to_owned();
                }
                AppEvent::ScanFinished {
                    checkouts,
                    errors,
                    skipped_cycles,
                    canceled,
                } => {
                    self.is_scanning = false;
                    self.checkouts = checkouts;
                    self.scan_errors = errors;
                    self.skipped_cycles = skipped_cycles;
                    self.status_note = if canceled {
                        "Scan canceled".to_owned()
                    } else {
                        format!("{} checkouts indexed", self.checkouts.len())
                    };
                    if self.selected_id.is_none() {
                        self.selected_id = self.checkouts.first().map(|r| r.checkout_id.0.clone());
                    }
                }
                AppEvent::CheckoutUpdated { checkout } => {
                    let id = checkout.checkout_id.0.clone();
                    if let Some(slot) = self.checkouts.iter_mut().find(|r| r.checkout_id.0 == id) {
                        *slot = checkout;
                    } else {
                        self.checkouts.push(checkout);
                    }
                    if self.dock_tab == DockTab::Changes
                        && self.selected_id.as_deref() == Some(id.as_str())
                        && let Some(row) = self.checkouts.iter().find(|r| r.checkout_id.0 == id)
                        && !row.is_missing
                        && row.kind.is_supported_for_local_status()
                    {
                        self.send(AppCommand::LoadChanges {
                            checkout_id: id,
                            path: row.canonical_path.clone(),
                        });
                    }
                }
                AppEvent::CheckoutMissing { checkout_id } => {
                    if let Some(row) = self
                        .checkouts
                        .iter_mut()
                        .find(|r| r.checkout_id.0 == checkout_id)
                    {
                        row.is_missing = true;
                    }
                }
                AppEvent::ChangesLoaded { checkout_id, files } => {
                    if self.selected_id.as_deref() == Some(checkout_id.as_str()) {
                        self.loaded_changes_for = Some(checkout_id);
                        self.loaded_changes = files;
                    }
                }
                AppEvent::Relocated {
                    old_id,
                    new_checkout,
                } => {
                    let new_id = new_checkout.checkout_id.0.clone();
                    self.checkouts
                        .retain(|r| r.checkout_id.0 != old_id && r.checkout_id.0 != new_id);
                    self.checkouts.push(new_checkout);
                    self.selected_id = Some(new_id);
                    self.relocate_target_id = None;
                    self.relocate_input.clear();
                    self.last_error = None;
                    self.status_note = "Checkout relocated".to_owned();
                }
                AppEvent::StatusNotice(msg) => {
                    self.status_note = msg;
                }
                AppEvent::Error(err) => {
                    self.last_error = Some(err);
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.screen = Screen::Dashboard;
            self.focus_search_requested = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            if !self.prefs.roots.is_empty() {
                self.send(AppCommand::RefreshAll);
            } else if let Some(sel) = self.selected_row().cloned()
                && !sel.is_missing
            {
                self.send(AppCommand::RefreshCheckout {
                    checkout_id: sel.checkout_id.0,
                    path: sel.canonical_path,
                });
            }
        }
        if self.relocate_target_id.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.relocate_target_id = None;
            self.relocate_input.clear();
        }
    }

    fn selected_row(&self) -> Option<&CheckoutRecord> {
        let id = self.selected_id.as_deref()?;
        self.checkouts.iter().find(|r| r.checkout_id.0 == id)
    }

    fn select_checkout(&mut self, id: String) {
        if self.selected_id.as_deref() != Some(id.as_str()) {
            self.selected_id = Some(id.clone());
            self.loaded_changes_for = None;
            self.loaded_changes.clear();
            self.send(AppCommand::SetActiveCheckout {
                checkout_id: Some(id.clone()),
            });
            if self.dock_tab == DockTab::Changes
                && let Some(row) = self.checkouts.iter().find(|r| r.checkout_id.0 == id)
                && !row.is_missing
                && row.kind.is_supported_for_local_status()
            {
                self.send(AppCommand::LoadChanges {
                    checkout_id: id,
                    path: row.canonical_path.clone(),
                });
            }
        }
    }

    fn toggle_favorite(&mut self, id: &str) {
        if let Some(pos) = self.prefs.favorite_ids.iter().position(|x| x == id) {
            self.prefs.favorite_ids.remove(pos);
        } else {
            self.prefs.favorite_ids.push(id.to_owned());
        }
        self.persist_prefs();
    }

    fn toggle_hidden(&mut self, id: &str) {
        if let Some(pos) = self.prefs.hidden_ids.iter().position(|x| x == id) {
            self.prefs.hidden_ids.remove(pos);
        } else {
            self.prefs.hidden_ids.push(id.to_owned());
        }
        self.persist_prefs();
    }

    fn forget_row(&mut self, id: &str) {
        forget_checkout(&mut self.checkouts, &mut self.prefs, id);
        if self.selected_id.as_deref() == Some(id) {
            self.selected_id = self.checkouts.first().map(|r| r.checkout_id.0.clone());
        }
        self.persist_prefs();
        self.status_note = "Checkout removed from inventory (files untouched).".to_owned();
    }

    fn add_root_and_scan(&mut self) {
        let trimmed = self.root_input.trim().to_owned();
        if trimmed.is_empty() {
            self.last_error = Some("Enter a folder path to scan.".to_owned());
            return;
        }
        if !Path::new(&trimmed).is_dir() {
            self.last_error = Some(format!("Folder does not exist: {trimmed}"));
            return;
        }
        if !self
            .prefs
            .roots
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&trimmed))
        {
            self.prefs.roots.push(trimmed);
        }
        self.root_input.clear();
        self.last_error = None;
        self.persist_prefs();
        self.send(AppCommand::ScanRoots {
            roots: self.prefs.roots.clone(),
            exclusions: self.prefs.exclusions.clone(),
        });
    }

    fn visible_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self
            .checkouts
            .iter()
            .enumerate()
            .filter(|(_, r)| matches_filters(r, &self.prefs.filters))
            .map(|(i, _)| i)
            .collect();
        let key = self.prefs.sort_key;
        let dir = self.prefs.sort_dir;
        indices
            .sort_by(|&a, &b| compare_checkouts(&self.checkouts[a], &self.checkouts[b], key, dir));
        indices
    }

    fn toggle_sort(&mut self, key: SortKey) {
        if self.prefs.sort_key == key {
            self.prefs.sort_dir = match self.prefs.sort_dir {
                SortDir::Asc => SortDir::Desc,
                SortDir::Desc => SortDir::Asc,
            };
        } else {
            self.prefs.sort_key = key;
            self.prefs.sort_dir = SortDir::Asc;
        }
        self.persist_prefs();
    }

    fn render_top_chrome(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        Panel::top("rp_title_strip")
            .frame(
                Frame::new()
                    .fill(t.rail)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0, t.divider)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(s::APP_NAME).strong().color(t.ink));
                    ui.label(RichText::new(s::M1_BANNER).small().color(t.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(s::PLATFORM_LABEL).small().color(t.muted));
                        if !self.status_note.is_empty() {
                            ui.label(
                                RichText::new(&self.status_note)
                                    .small()
                                    .color(t.accent_text),
                            );
                        }
                    });
                });
            });

        Panel::top("rp_nav_bar")
            .frame(
                Frame::new()
                    .fill(t.surface)
                    .inner_margin(Margin::symmetric(14, 8))
                    .stroke(Stroke::new(1.0, t.divider)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (screen, label) in [
                        (Screen::Dashboard, s::NAV_DASHBOARD),
                        (Screen::Activity, s::NAV_ACTIVITY),
                        (Screen::Operations, s::NAV_OPERATIONS),
                        (Screen::Settings, s::NAV_SETTINGS),
                    ] {
                        let active = self.screen == screen;
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .color(if active { t.accent_fg } else { t.ink })
                                .strong(),
                        )
                        .fill(if active { t.accent } else { t.surface })
                        .stroke(Stroke::new(
                            1.0,
                            if active { t.accent } else { t.control_border },
                        ));
                        if ui.add(btn).clicked() {
                            self.screen = screen;
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ahead = self.checkouts.iter().filter(|r| r.is_ahead()).count();
                        let diverged = self.checkouts.iter().filter(|r| r.is_diverged()).count();
                        let modified = self.checkouts.iter().filter(|r| r.is_modified()).count();
                        ui.label(
                            RichText::new(s::summary_counts(
                                self.checkouts.len(),
                                ahead,
                                diverged,
                                modified,
                            ))
                            .small()
                            .color(t.muted),
                        );
                    });
                });
            });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        if let Some(err) = self.last_error.clone() {
            Frame::new()
                .fill(t.error_tint)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(err).color(t.error_on_tint));
                        if ui.button("Dismiss").clicked() {
                            self.last_error = None;
                        }
                    });
                });
            ui.add_space(6.0);
        }

        // Combinable filter strip and search bar rendered first for exact UIA/Narrator order.
        let mut prefs_dirty = false;
        ui.horizontal_wrapped(|ui| {
            type FilterToggle = (&'static str, bool, fn(&mut AppPreferences));
            let toggles: [FilterToggle; 7] = [
                (s::FILTER_FAVORITE, self.prefs.filters.only_favorites, |p| {
                    p.filters.only_favorites = !p.filters.only_favorites
                }),
                (s::FILTER_AHEAD, self.prefs.filters.only_ahead, |p| {
                    p.filters.only_ahead = !p.filters.only_ahead
                }),
                (s::FILTER_DIVERGED, self.prefs.filters.only_diverged, |p| {
                    p.filters.only_diverged = !p.filters.only_diverged
                }),
                (s::FILTER_MODIFIED, self.prefs.filters.only_modified, |p| {
                    p.filters.only_modified = !p.filters.only_modified
                }),
                (s::FILTER_STALE, self.prefs.filters.only_stale, |p| {
                    p.filters.only_stale = !p.filters.only_stale
                }),
                (
                    s::FILTER_ATTENTION,
                    self.prefs.filters.only_attention,
                    |p| p.filters.only_attention = !p.filters.only_attention,
                ),
                (s::FILTER_SHOW_HIDDEN, self.prefs.filters.show_hidden, |p| {
                    p.filters.show_hidden = !p.filters.show_hidden
                }),
            ];
            for (label, active, toggle_fn) in toggles {
                let btn = egui::Button::new(RichText::new(label).color(if active {
                    t.accent_fg
                } else {
                    t.ink
                }))
                .fill(if active { t.accent } else { t.surface })
                .stroke(Stroke::new(
                    1.0,
                    if active { t.accent } else { t.control_border },
                ));
                if ui.add(btn).clicked() {
                    toggle_fn(&mut self.prefs);
                    prefs_dirty = true;
                }
            }
            if self.prefs.filters.has_active_filter() && ui.button(s::BTN_CLEAR_FILTERS).clicked() {
                self.prefs.filters.clear();
                prefs_dirty = true;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.is_scanning {
                    if ui.button(s::BTN_CANCEL_SCAN).clicked() {
                        self.send(AppCommand::CancelScan);
                    }
                } else if ui
                    .add_enabled(
                        !self.prefs.roots.is_empty(),
                        egui::Button::new(s::BTN_REFRESH),
                    )
                    .clicked()
                {
                    self.send(AppCommand::RefreshAll);
                }
                let edit = egui::TextEdit::singleline(&mut self.prefs.filters.search_query)
                    .hint_text(s::SEARCH_PLACEHOLDER)
                    .desired_width(220.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::SEARCH_A11Y_LABEL)
                });
                if resp.changed() {
                    prefs_dirty = true;
                }
                if self.focus_search_requested {
                    resp.request_focus();
                    self.focus_search_requested = false;
                }
            });
        });
        if prefs_dirty {
            self.persist_prefs();
        }

        ui.add_space(4.0);
        ui.label(RichText::new(s::SYNC_DISCLAIMER).small().color(t.muted));
        ui.add_space(6.0);

        if self.checkouts.is_empty() && !self.is_scanning {
            self.render_empty_onboarding(ui, t);
            return;
        }

        if self.checkouts.is_empty() && self.is_scanning {
            Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.divider))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(s::STATE_SCANNING_TITLE).strong().color(t.ink));
                    });
                });
            return;
        }

        let dock_reserve = if self.dock_open { 170.0 } else { 42.0 };
        let table_height = (ui.available_height() - dock_reserve).max(160.0);

        let visible = self.visible_indices();
        if visible.is_empty() {
            Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.divider))
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(s::STATE_NO_MATCH_TITLE).strong().color(t.ink));
                        ui.label(RichText::new(s::STATE_NO_MATCH_BODY).color(t.muted));
                        if ui.button(s::BTN_CLEAR_FILTERS).clicked() {
                            self.prefs.filters.clear();
                            self.persist_prefs();
                        }
                    });
                });
        } else {
            self.render_table(ui, t, &visible, table_height);
        }

        ui.add_space(6.0);
        // Context dock rendered AFTER the table inside CentralPanel so UIA/Narrator order matches visual order.
        self.render_inline_dock(ui, t);
    }

    fn render_empty_onboarding(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .inner_margin(Margin::same(28))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(s::STATE_EMPTY_TITLE).strong().color(t.ink));
                    ui.add_space(4.0);
                    ui.label(RichText::new(s::STATE_EMPTY_BODY).color(t.muted));
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(s::SCAN_ROOT_LABEL).color(t.ink));
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.root_input)
                                .hint_text(s::SCAN_ROOT_HINT)
                                .desired_width(300.0),
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                s::SCAN_ROOT_LABEL,
                            )
                        });
                        let scan_btn = egui::Button::new(
                            RichText::new(s::BTN_ADD_AND_SCAN).color(t.accent_fg),
                        )
                        .fill(t.accent);
                        if ui.add(scan_btn).clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                        {
                            self.add_root_and_scan();
                        }
                    });
                });
            });
    }

    fn render_table(
        &mut self,
        ui: &mut egui::Ui,
        t: MossTokens,
        visible: &[usize],
        max_height: f32,
    ) {
        let now = Utc::now();
        let mut clicked_sort: Option<SortKey> = None;
        let mut select_id: Option<String> = None;
        let mut open_folder_path: Option<String> = None;
        let mut toggle_fav_id: Option<String> = None;

        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(false)
                    .resizable(true)
                    .max_scroll_height(max_height)
                    .column(Column::initial(190.0).at_least(130.0))
                    .column(Column::initial(120.0).at_least(85.0))
                    .column(Column::initial(135.0).at_least(95.0))
                    .column(Column::initial(145.0).at_least(110.0))
                    .column(Column::remainder().at_least(160.0))
                    .column(Column::initial(85.0).at_least(70.0))
                    .column(Column::initial(140.0).at_least(110.0))
                    .header(28.0, |mut header| {
                        let headers = [
                            (s::COL_REPOSITORY, Some(SortKey::Repository)),
                            (s::COL_BRANCH, None),
                            (s::COL_WORKING_TREE, Some(SortKey::WorkingTree)),
                            (s::COL_REMOTE_COMPARE, Some(SortKey::Ahead)),
                            (s::COL_LATEST_COMMIT, None),
                            (s::COL_CHECKED, Some(SortKey::LastChecked)),
                            (s::COL_ACTION, None),
                        ];
                        for (label, sort_opt) in headers {
                            header.col(|ui| {
                                if let Some(key) = sort_opt {
                                    let suffix = if self.prefs.sort_key == key {
                                        match self.prefs.sort_dir {
                                            SortDir::Asc => " (asc)",
                                            SortDir::Desc => " (desc)",
                                        }
                                    } else {
                                        ""
                                    };
                                    if ui
                                        .button(
                                            RichText::new(format!("{label}{suffix}"))
                                                .small()
                                                .strong()
                                                .color(t.muted),
                                        )
                                        .clicked()
                                    {
                                        clicked_sort = Some(key);
                                    }
                                } else {
                                    ui.label(RichText::new(label).small().strong().color(t.muted));
                                }
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(34.0, visible.len(), |mut row_ui| {
                            let row = &self.checkouts[visible[row_ui.index()]];
                            let is_sel =
                                self.selected_id.as_deref() == Some(row.checkout_id.0.as_str());
                            let wt_label = format_working_tree(row);
                            let sync_label = format_sync_state(row);
                            let display = row.display_repo();
                            let a11y = s::row_a11y_label(
                                &display,
                                row.branch_label(),
                                &sync_label,
                                &wt_label,
                            );
                            row_ui.set_selected(is_sel);

                            row_ui.col(|ui| {
                                let label = if row.is_favorite {
                                    format!("* {display}")
                                } else {
                                    display.clone()
                                };
                                let resp = ui.selectable_label(is_sel, label);
                                resp.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::Role::Button,
                                        true,
                                        is_sel,
                                        &a11y,
                                    )
                                });
                                if resp.clicked() {
                                    select_id = Some(row.checkout_id.0.clone());
                                }
                            });
                            row_ui.col(|ui| {
                                ui.label(
                                    RichText::new(row.branch_label()).monospace().color(t.muted),
                                );
                            });
                            row_ui.col(|ui| {
                                let col = if row.is_missing {
                                    t.error
                                } else if row.is_modified() {
                                    t.warning
                                } else {
                                    t.muted
                                };
                                ui.label(RichText::new(wt_label).color(col));
                            });
                            row_ui.col(|ui| {
                                let col = if row.is_missing {
                                    t.error
                                } else {
                                    match row.sync_state {
                                        SyncState::Ahead { .. } => t.accent_text,
                                        SyncState::Diverged { .. } | SyncState::DetachedHead => {
                                            t.error
                                        }
                                        SyncState::Stale => t.warning,
                                        SyncState::Synced => t.ok,
                                        _ => t.muted,
                                    }
                                };
                                ui.label(RichText::new(sync_label).color(col));
                            });
                            row_ui.col(|ui| {
                                let subject = row
                                    .latest_commit_subject
                                    .as_deref()
                                    .or(row.unsupported_reason.as_deref())
                                    .unwrap_or("");
                                ui.label(RichText::new(subject).color(t.muted));
                            });
                            row_ui.col(|ui| {
                                ui.label(
                                    RichText::new(format_age(now, row.last_inspected_at))
                                        .color(t.muted),
                                );
                            });
                            row_ui.col(|ui| {
                                ui.horizontal(|ui| {
                                    let fav_lbl = if row.is_favorite { "Unfav" } else { "Fav" };
                                    if ui.button(fav_lbl).clicked() {
                                        toggle_fav_id = Some(row.checkout_id.0.clone());
                                    }
                                    if !row.is_missing && ui.button(s::BTN_OPEN_FOLDER).clicked() {
                                        open_folder_path = Some(row.canonical_path.clone());
                                    }
                                });
                            });
                        });
                    });
            });

        if let Some(key) = clicked_sort {
            self.toggle_sort(key);
        }
        if let Some(id) = select_id {
            self.select_checkout(id);
        }
        if let Some(id) = toggle_fav_id {
            self.toggle_favorite(&id);
        }
        if let Some(path) = open_folder_path {
            self.open_folder_in_explorer(&path);
        }
    }

    fn render_inline_dock(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (tab, label) in [
                        (DockTab::Detail, s::DOCK_TAB_DETAIL),
                        (DockTab::Changes, s::DOCK_TAB_CHANGES),
                        (DockTab::Activity, s::DOCK_TAB_ACTIVITY),
                        (DockTab::Operations, s::DOCK_TAB_OPERATIONS),
                    ] {
                        let active = self.dock_open && self.dock_tab == tab;
                        if ui.selectable_label(active, label).clicked() {
                            self.dock_tab = tab;
                            self.dock_open = true;
                            if tab == DockTab::Changes
                                && let Some(row) = self.selected_row().cloned()
                                && !row.is_missing
                                && row.kind.is_supported_for_local_status()
                            {
                                self.send(AppCommand::LoadChanges {
                                    checkout_id: row.checkout_id.0,
                                    path: row.canonical_path,
                                });
                            }
                            self.persist_prefs();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let toggle = if self.dock_open {
                            s::DOCK_COLLAPSE
                        } else {
                            s::DOCK_EXPAND
                        };
                        if ui.button(toggle).clicked() {
                            self.dock_open = !self.dock_open;
                            self.persist_prefs();
                        }
                    });
                });

                if !self.dock_open {
                    return;
                }
                ui.separator();

                match self.dock_tab {
                    DockTab::Detail => {
                        let Some(row) = self.selected_row().cloned() else {
                            ui.label(RichText::new(s::DOCK_NO_SELECTION).color(t.muted));
                            return;
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(row.display_repo()).strong().color(t.ink));
                            let kind_label = match row.kind {
                                CheckoutKind::WorkingTree => "Working tree",
                                CheckoutKind::LinkedWorktree => "Linked worktree",
                                CheckoutKind::BareRepository => "Bare repository",
                                CheckoutKind::UninitializedSubmodule => "Uninitialized submodule",
                            };
                            ui.label(RichText::new(kind_label).small().color(t.muted));
                            ui.label(
                                RichText::new(&row.canonical_path)
                                    .monospace()
                                    .small()
                                    .color(t.muted),
                            );
                        });
                        if let Some(url) = &row.remote_url {
                            ui.label(
                                RichText::new(format!("Remote: {url}"))
                                    .monospace()
                                    .small()
                                    .color(t.muted),
                            );
                        }
                        if let Some(reason) = &row.unsupported_reason {
                            ui.label(RichText::new(reason).small().color(t.warning));
                        }
                        if row.is_missing {
                            ui.label(RichText::new(s::STATE_MISSING_NOTE).small().color(t.error));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if !row.is_missing && ui.button(s::BTN_OPEN_FOLDER).clicked() {
                                self.open_folder_in_explorer(&row.canonical_path);
                            }
                            let fav_btn = if row.is_favorite {
                                s::BTN_UNFAVORITE
                            } else {
                                s::BTN_FAVORITE
                            };
                            if ui.button(fav_btn).clicked() {
                                self.toggle_favorite(&row.checkout_id.0);
                            }
                            let hide_btn = if row.is_hidden {
                                s::BTN_UNHIDE
                            } else {
                                s::BTN_HIDE
                            };
                            if ui.button(hide_btn).clicked() {
                                self.toggle_hidden(&row.checkout_id.0);
                            }
                            if row.is_missing && ui.button(s::BTN_RELOCATE).clicked() {
                                self.relocate_target_id = Some(row.checkout_id.0.clone());
                                self.relocate_input = row.canonical_path.clone();
                            }
                            if ui.button(s::BTN_FORGET).clicked() {
                                self.forget_row(&row.checkout_id.0);
                            }
                        });
                    }
                    DockTab::Changes => {
                        let Some(row) = self.selected_row().cloned() else {
                            ui.label(RichText::new(s::DOCK_NO_SELECTION).color(t.muted));
                            return;
                        };
                        if row.is_missing || !row.kind.is_supported_for_local_status() {
                            ui.label(RichText::new(s::DOCK_CHANGES_UNSUPPORTED).color(t.muted));
                            return;
                        }
                        if self.loaded_changes_for.as_deref() != Some(row.checkout_id.0.as_str()) {
                            ui.label(RichText::new(s::DOCK_CHANGES_LOADING).color(t.muted));
                            return;
                        }
                        if self.loaded_changes.is_empty() {
                            ui.label(RichText::new(s::DOCK_CHANGES_EMPTY).color(t.ok));
                        } else {
                            ScrollArea::vertical().max_height(88.0).show(ui, |ui| {
                                for file in &self.loaded_changes {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format_changed_status(file.status))
                                                .small()
                                                .color(t.warning),
                                        );
                                        ui.label(
                                            RichText::new(&file.path)
                                                .monospace()
                                                .small()
                                                .color(t.ink),
                                        );
                                    });
                                }
                            });
                        }
                    }
                    DockTab::Activity => {
                        ui.label(RichText::new(s::ACTIVITY_SUBTITLE).color(t.muted));
                    }
                    DockTab::Operations => {
                        ui.label(RichText::new(s::OPERATIONS_SUBTITLE).color(t.muted));
                    }
                }
            });
    }

    fn render_settings_screen(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new(s::NAV_SETTINGS).strong().color(t.ink));
            ui.label(RichText::new(s::SETTINGS_SUBTITLE).color(t.muted));
            ui.separator();

            ui.label(RichText::new(s::SCAN_ROOTS_HEADING).strong().color(t.ink));
            ui.horizontal_wrapped(|ui| {
                let edit = egui::TextEdit::singleline(&mut self.root_input)
                    .hint_text(s::SCAN_ROOT_HINT)
                    .desired_width(320.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::SCAN_ROOT_LABEL)
                });
                if ui.button(s::BTN_ADD_AND_SCAN).clicked() {
                    self.add_root_and_scan();
                }
                if self.is_scanning {
                    if ui.button(s::BTN_CANCEL_SCAN).clicked() {
                        self.send(AppCommand::CancelScan);
                    }
                } else if ui
                    .add_enabled(
                        !self.prefs.roots.is_empty(),
                        egui::Button::new(s::BTN_SCAN_FOLDERS),
                    )
                    .clicked()
                {
                    self.send(AppCommand::ScanRoots {
                        roots: self.prefs.roots.clone(),
                        exclusions: self.prefs.exclusions.clone(),
                    });
                }
            });

            if self.prefs.roots.is_empty() {
                ui.label(RichText::new(s::SCAN_NO_ROOTS).color(t.muted));
            } else {
                let mut remove_idx: Option<usize> = None;
                for (i, root) in self.prefs.roots.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(root).monospace().color(t.ink));
                        if ui.button(s::BTN_REMOVE).clicked() {
                            remove_idx = Some(i);
                        }
                    });
                }
                if let Some(i) = remove_idx {
                    self.prefs.roots.remove(i);
                    self.persist_prefs();
                }
            }

            ui.add_space(10.0);
            ui.label(RichText::new(s::EXCLUSIONS_LABEL).strong().color(t.ink));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.exclusions_input).desired_width(360.0));
                if ui.button(s::BTN_SAVE_EXCLUSIONS).clicked() {
                    self.prefs.exclusions = self
                        .exclusions_input
                        .split(',')
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned)
                        .collect();
                    self.persist_prefs();
                    self.status_note = "Exclusions saved".to_owned();
                }
            });

            if !self.scan_errors.is_empty() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new(s::SCAN_ERRORS_HEADING)
                        .strong()
                        .color(t.error),
                );
                for err in &self.scan_errors {
                    ui.label(
                        RichText::new(format!("{}: {}", err.path, err.reason))
                            .small()
                            .color(t.error),
                    );
                }
            }
            if self.skipped_cycles > 0 {
                ui.label(
                    RichText::new(format!(
                        "Skipped {} symlink/reparse or duplicate directory references.",
                        self.skipped_cycles
                    ))
                    .small()
                    .color(t.muted),
                );
            }

            ui.add_space(12.0);
            ui.label(RichText::new(s::SETTINGS_APPEARANCE).strong().color(t.ink));
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.theme_mode == ThemeMode::Light, s::BTN_THEME_LIGHT)
                    .clicked()
                {
                    self.theme_mode = ThemeMode::Light;
                    apply_theme(ui.ctx(), self.theme_mode);
                    self.persist_prefs();
                }
                if ui
                    .selectable_label(self.theme_mode == ThemeMode::Dark, s::BTN_THEME_DARK)
                    .clicked()
                {
                    self.theme_mode = ThemeMode::Dark;
                    apply_theme(ui.ctx(), self.theme_mode);
                    self.persist_prefs();
                }
            });

            ui.add_space(12.0);
            ui.label(RichText::new(s::SETTINGS_SECURITY).strong().color(t.ink));
            ui.label(RichText::new(s::SETTINGS_SECURITY_BODY).color(t.muted));
            ui.add_space(8.0);
            ui.label(
                RichText::new(s::SETTINGS_PUBLISHING_GATE)
                    .strong()
                    .color(t.ink),
            );
            ui.label(RichText::new(s::SETTINGS_PUBLISHING_GATE_BODY).color(t.warning));
        });
    }

    fn render_relocate_modal(&mut self, ctx: &Context, t: MossTokens) {
        let Some(old_id) = self.relocate_target_id.clone() else {
            return;
        };
        Window::new(s::BTN_RELOCATE)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.control_border))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                let edit = egui::TextEdit::singleline(&mut self.relocate_input)
                    .hint_text(s::RELOCATE_PLACEHOLDER)
                    .desired_width(340.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::RELOCATE_A11Y)
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(s::BTN_CANCEL).clicked() {
                        self.relocate_target_id = None;
                        self.relocate_input.clear();
                    }
                    if ui.button(s::BTN_APPLY_RELOCATE).clicked() {
                        self.send(AppCommand::RelocateCheckout {
                            old_id,
                            new_path: self.relocate_input.trim().to_owned(),
                        });
                    }
                });
            });
    }

    fn open_folder_in_explorer(&mut self, path: &str) {
        let candidate = Path::new(path);
        if !candidate.is_dir() {
            self.last_error = Some(format!("Folder does not exist: {path}"));
            return;
        }
        #[cfg(windows)]
        {
            if let Err(err) = std::process::Command::new("explorer.exe")
                .arg(candidate)
                .spawn()
            {
                self.last_error = Some(format!("Unable to open folder: {err}"));
            }
        }
        #[cfg(not(windows))]
        {
            self.status_note = format!("Open folder is implemented for Windows: {path}");
        }
    }
}

impl eframe::App for RepoPilotApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);
        self.handle_shortcuts(&ctx);
        let t = MossTokens::for_mode(self.theme_mode);
        self.render_top_chrome(ui, t);
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(t.canvas)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ui, |ui| match self.screen {
                Screen::Dashboard => self.render_dashboard(ui, t),
                Screen::Activity => {
                    ui.label(RichText::new(s::NAV_ACTIVITY).strong().color(t.ink));
                    ui.label(RichText::new(s::ACTIVITY_SUBTITLE).color(t.muted));
                }
                Screen::Operations => {
                    ui.label(RichText::new(s::NAV_OPERATIONS).strong().color(t.ink));
                    ui.label(RichText::new(s::OPERATIONS_SUBTITLE).color(t.muted));
                }
                Screen::Settings => self.render_settings_screen(ui, t),
            });
        self.render_relocate_modal(&ctx, t);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.send(AppCommand::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_app_starts_empty_with_no_fake_rows() {
        let app = RepoPilotApp::detached();
        assert!(app.checkouts.is_empty());
        assert_eq!(app.screen, Screen::Dashboard);
        assert_eq!(app.dock_tab, DockTab::Detail);
    }
}
