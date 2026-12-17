pub mod state;
pub mod theme;

use egui::{
    Align, CentralPanel, Color32, Context, Frame, Key, Layout, Margin, Modifiers, Panel, RichText,
    Stroke, Vec2, Window,
};
use egui_extras::{Column, TableBuilder};
use repopilot_domain::sync::SyncState;
use repopilot_strings as s;
use state::{
    ActivityRow, DashboardRow, DockTab, FilterKey, OperationRow, PreviewDataState, Screen,
    sample_activity, sample_operations, sample_rows_for_m0,
};
use theme::{MossTokens, ThemeMode, apply_theme};

#[derive(Debug)]
pub struct RepoPilotApp {
    theme_mode: ThemeMode,
    screen: Screen,
    filter: FilterKey,
    search: String,
    rows: Vec<DashboardRow>,
    activity: Vec<ActivityRow>,
    operations: Vec<OperationRow>,
    selected_id: Option<String>,
    dock_open: bool,
    dock_tab: DockTab,
    data_state: PreviewDataState,
    push_modal_row_id: Option<String>,
    focus_cancel_on_open: bool,
    focus_search_requested: bool,
    status_note: String,
}

impl Default for RepoPilotApp {
    fn default() -> Self {
        Self::new()
    }
}

impl RepoPilotApp {
    pub fn new() -> Self {
        Self {
            theme_mode: ThemeMode::Light,
            screen: Screen::Dashboard,
            filter: FilterKey::All,
            search: String::new(),
            rows: sample_rows_for_m0(500),
            activity: sample_activity(),
            operations: sample_operations(),
            selected_id: Some("api-main".to_owned()),
            dock_open: true,
            dock_tab: DockTab::Detail,
            data_state: PreviewDataState::Normal,
            push_modal_row_id: None,
            focus_cancel_on_open: false,
            focus_search_requested: false,
            status_note: String::new(),
        }
    }

    fn matches_filter(&self, row: &DashboardRow, filter: FilterKey) -> bool {
        match filter {
            FilterKey::All => true,
            FilterKey::Ahead => matches!(row.sync_state, SyncState::Ahead { ahead } if ahead > 0),
            FilterKey::Diverged => matches!(row.sync_state, SyncState::Diverged { .. }),
            FilterKey::Modified => row.is_modified,
            FilterKey::Stale => matches!(row.sync_state, SyncState::Stale),
            FilterKey::Attention => matches!(
                row.sync_state,
                SyncState::DetachedHead
                    | SyncState::UnbornBranch
                    | SyncState::NoUpstream
                    | SyncState::UpstreamMissing
                    | SyncState::UnknownAncestry { .. }
            ),
        }
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let query = self.search.trim().to_ascii_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| self.matches_filter(row, self.filter))
            .filter(|(_, row)| {
                if query.is_empty() {
                    return true;
                }
                row.owner.to_ascii_lowercase().contains(&query)
                    || row.repo.to_ascii_lowercase().contains(&query)
                    || row.branch.to_ascii_lowercase().contains(&query)
                    || row.path.to_ascii_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        let ctrl_k = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K));
        if ctrl_k {
            self.screen = Screen::Dashboard;
            self.focus_search_requested = true;
        }
        let f5 = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5));
        if f5 {
            self.status_note = "Refresh requested (M0 sample shell)".to_owned();
        }
        if self.push_modal_row_id.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.push_modal_row_id = None;
            self.status_note = "Push preview canceled.".to_owned();
        }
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
                    ui.label(RichText::new(s::PREVIEW_BANNER).small().color(t.muted));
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
                let unread = self.activity.iter().filter(|a| a.unread).count();
                ui.horizontal_wrapped(|ui| {
                    for (screen, label) in [
                        (Screen::Dashboard, s::NAV_DASHBOARD.to_owned()),
                        (Screen::Activity, s::activity_nav_label(unread)),
                        (Screen::Operations, s::NAV_OPERATIONS.to_owned()),
                        (Screen::Settings, s::NAV_SETTINGS.to_owned()),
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
                        let ahead = self
                            .rows
                            .iter()
                            .filter(|r| self.matches_filter(r, FilterKey::Ahead))
                            .count();
                        ui.label(
                            RichText::new(format!(
                                "{} monitored · {} ready",
                                self.rows.len(),
                                ahead
                            ))
                            .small()
                            .color(t.muted),
                        );
                    });
                });
            });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        let counts = [
            (FilterKey::All, s::FILTER_ALL),
            (FilterKey::Ahead, s::FILTER_AHEAD),
            (FilterKey::Diverged, s::FILTER_DIVERGED),
            (FilterKey::Modified, s::FILTER_MODIFIED),
            (FilterKey::Stale, s::FILTER_STALE),
            (FilterKey::Attention, s::FILTER_ATTENTION),
        ];

        ui.horizontal_wrapped(|ui| {
            for (key, label) in counts {
                let n = self
                    .rows
                    .iter()
                    .filter(|r| self.matches_filter(r, key))
                    .count();
                let active = self.filter == key;
                let btn =
                    egui::Button::new(RichText::new(format!("{label} ({n})")).color(if active {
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
                    self.filter = key;
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(s::BTN_REFRESH).clicked() {
                    self.status_note = "Refresh requested (M0 sample shell)".to_owned();
                }
                let edit = egui::TextEdit::singleline(&mut self.search)
                    .hint_text(s::SEARCH_PLACEHOLDER)
                    .desired_width(240.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::SEARCH_A11Y_LABEL)
                });
                if self.focus_search_requested {
                    resp.request_focus();
                    self.focus_search_requested = false;
                }
            });
        });

        ui.add_space(6.0);

        match self.data_state {
            PreviewDataState::Empty => {
                self.render_state_panel(
                    ui,
                    t,
                    s::STATE_EMPTY_TITLE,
                    s::STATE_EMPTY_BODY,
                    t.ink,
                    true,
                );
                return;
            }
            PreviewDataState::Loading => {
                self.render_state_panel(
                    ui,
                    t,
                    s::STATE_LOADING_TITLE,
                    s::STATE_LOADING_BODY,
                    t.muted,
                    false,
                );
                return;
            }
            PreviewDataState::Offline => {
                self.render_state_panel(
                    ui,
                    t,
                    s::STATE_OFFLINE_TITLE,
                    s::STATE_OFFLINE_BODY,
                    t.error,
                    true,
                );
                return;
            }
            PreviewDataState::Normal => {}
        }

        let visible = self.filtered_indices();
        if visible.is_empty() {
            Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.divider))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(s::STATE_NO_MATCH_TITLE).strong().color(t.ink));
                        ui.label(RichText::new(s::STATE_NO_MATCH_BODY).color(t.muted));
                        if ui.button(s::BTN_CLEAR_FILTERS).clicked() {
                            self.filter = FilterKey::All;
                            self.search.clear();
                        }
                    });
                });
            return;
        }

        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .show(ui, |ui| {
                let avail_h = ui.available_height().max(180.0);
                TableBuilder::new(ui)
                    .striped(false)
                    .resizable(true)
                    .max_scroll_height(avail_h)
                    .column(Column::initial(160.0).at_least(120.0))
                    .column(Column::initial(110.0).at_least(90.0))
                    .column(Column::initial(110.0).at_least(90.0))
                    .column(Column::initial(140.0).at_least(110.0))
                    .column(Column::remainder().at_least(180.0))
                    .column(Column::initial(130.0).at_least(100.0))
                    .column(Column::initial(90.0).at_least(75.0))
                    .column(Column::initial(130.0).at_least(110.0))
                    .header(28.0, |mut header| {
                        for col in [
                            s::COL_REPOSITORY,
                            s::COL_BRANCH,
                            s::COL_WORKING_TREE,
                            s::COL_REMOTE_COMPARE,
                            s::COL_LATEST_COMMIT,
                            s::COL_RECENT_TAG,
                            s::COL_LAST_CHECKED,
                            s::COL_ACTION,
                        ] {
                            header.col(|ui| {
                                ui.label(RichText::new(col).strong().color(t.muted));
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(34.0, visible.len(), |mut row_ui| {
                            let idx = visible[row_ui.index()];
                            let row = &self.rows[idx];
                            let is_sel = self.selected_id.as_deref() == Some(row.id.as_str());
                            let row_id = row.id.clone();
                            let can_push = row.can_review_push;
                            let a11y = s::row_a11y_label(
                                &row.owner,
                                &row.repo,
                                &row.branch,
                                &row.sync_label,
                            );
                            row_ui.set_selected(is_sel);

                            row_ui.col(|ui| {
                                let label = format!("{}/{}", row.owner, row.repo);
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
                                    self.selected_id = Some(row_id.clone());
                                }
                            });
                            row_ui.col(|ui| {
                                ui.label(RichText::new(&row.branch).monospace().color(t.muted));
                            });
                            row_ui.col(|ui| {
                                let col = if row.is_modified { t.warning } else { t.muted };
                                ui.label(RichText::new(&row.working_tree_label).color(col));
                            });
                            row_ui.col(|ui| {
                                let col = match row.sync_state {
                                    SyncState::Ahead { .. } => t.accent_text,
                                    SyncState::Diverged { .. } | SyncState::DetachedHead => t.error,
                                    SyncState::Stale => t.warning,
                                    SyncState::Synced => t.ok,
                                    _ => t.muted,
                                };
                                ui.label(RichText::new(&row.sync_label).color(col));
                            });
                            row_ui.col(|ui| {
                                ui.label(RichText::new(&row.latest_commit).color(t.muted));
                            });
                            row_ui.col(|ui| {
                                let col = if row.has_new_tag {
                                    t.accent_text
                                } else {
                                    t.muted
                                };
                                ui.label(RichText::new(&row.recent_tag).color(col));
                            });
                            row_ui.col(|ui| {
                                ui.label(RichText::new(&row.last_checked).color(t.muted));
                            });
                            row_ui.col(|ui| {
                                let btn = egui::Button::new(
                                    RichText::new(&row.action_label).color(if can_push {
                                        t.accent_fg
                                    } else {
                                        t.ink
                                    }),
                                )
                                .fill(if can_push { t.accent } else { t.surface })
                                .stroke(Stroke::new(
                                    1.0,
                                    if can_push { t.accent } else { t.control_border },
                                ));
                                let resp = ui.add(btn);
                                if resp.clicked() {
                                    self.selected_id = Some(row_id.clone());
                                    if can_push {
                                        self.push_modal_row_id = Some(row_id.clone());
                                        self.focus_cancel_on_open = true;
                                    } else {
                                        self.dock_open = true;
                                        self.dock_tab = DockTab::Detail;
                                    }
                                }
                            });
                        });
                    });
            });
    }

    fn render_state_panel(
        &mut self,
        ui: &mut egui::Ui,
        t: MossTokens,
        title: &str,
        body: &str,
        title_color: Color32,
        show_restore: bool,
    ) {
        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .inner_margin(Margin::same(28))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(title).strong().color(title_color));
                    ui.add_space(4.0);
                    ui.label(RichText::new(body).color(t.muted));
                    if show_restore && ui.button(s::BTN_RESTORE_SAMPLE).clicked() {
                        self.data_state = PreviewDataState::Normal;
                    }
                });
            });
    }

    fn render_dock(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        Panel::bottom("rp_context_dock")
            .frame(
                Frame::new()
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.divider))
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let unread = self.activity.iter().filter(|a| a.unread).count();
                    for (tab, label) in [
                        (DockTab::Detail, s::DOCK_TAB_DETAIL.to_owned()),
                        (
                            DockTab::Activity,
                            format!("{} ({unread})", s::DOCK_TAB_ACTIVITY),
                        ),
                        (DockTab::Operations, s::DOCK_TAB_OPERATIONS.to_owned()),
                    ] {
                        let active = self.dock_open && self.dock_tab == tab;
                        if ui.selectable_label(active, label).clicked() {
                            self.dock_tab = tab;
                            self.dock_open = true;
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
                        }
                    });
                });

                if !self.dock_open {
                    return;
                }
                ui.separator();
                match self.dock_tab {
                    DockTab::Detail => {
                        let selected = self
                            .selected_id
                            .as_deref()
                            .and_then(|id| self.rows.iter().find(|r| r.id == id));
                        if let Some(row) = selected {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("{}/{}", row.owner, row.repo))
                                        .strong()
                                        .color(t.ink),
                                );
                                ui.label(RichText::new(&row.path).monospace().color(t.muted));
                                ui.label(
                                    RichText::new(format!("{} -> {}", row.branch, row.upstream))
                                        .monospace()
                                        .color(t.muted),
                                );
                            });
                            ui.label(RichText::new(&row.detail_note).color(t.muted));
                        } else {
                            ui.label(RichText::new(s::DOCK_NO_SELECTION).color(t.muted));
                        }
                    }
                    DockTab::Activity => {
                        for item in &self.activity {
                            ui.label(format!(
                                "{}: {} ({}) · {}",
                                item.kind, item.repo, item.ref_line, item.observed_at
                            ));
                        }
                    }
                    DockTab::Operations => {
                        for op in &self.operations {
                            ui.label(format!(
                                "{} {} · {} ({})",
                                op.repo, op.dest, op.summary, op.status
                            ));
                        }
                    }
                }
            });
    }

    fn render_activity_screen(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(s::NAV_ACTIVITY).strong().color(t.ink));
            let unread = self.activity.iter().filter(|a| a.unread).count();
            if ui
                .add_enabled(unread > 0, egui::Button::new(s::BTN_MARK_ALL_READ))
                .clicked()
            {
                for item in &mut self.activity {
                    item.unread = false;
                }
            }
        });
        ui.label(RichText::new(s::ACTIVITY_SUBTITLE).color(t.muted));
        ui.separator();
        for item in &self.activity {
            ui.label(format!(
                "{}{} · {} · {} · {}",
                if item.unread { "Unread · " } else { "" },
                item.kind,
                item.repo,
                item.ref_line,
                item.observed_at
            ));
        }
    }

    fn render_operations_screen(&self, ui: &mut egui::Ui, t: MossTokens) {
        ui.label(RichText::new(s::NAV_OPERATIONS).strong().color(t.ink));
        ui.label(RichText::new(s::OPERATIONS_SUBTITLE).color(t.muted));
        ui.separator();
        for op in &self.operations {
            ui.label(format!(
                "{} {} · {} · {} · {}",
                op.repo, op.dest, op.summary, op.status, op.time
            ));
        }
    }

    fn render_settings_screen(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        ui.label(RichText::new(s::NAV_SETTINGS).strong().color(t.ink));
        ui.label(RichText::new(s::SETTINGS_SUBTITLE).color(t.muted));
        ui.separator();

        ui.label(RichText::new(s::SETTINGS_APPEARANCE).strong().color(t.ink));
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.theme_mode == ThemeMode::Light, s::BTN_THEME_LIGHT)
                .clicked()
            {
                self.theme_mode = ThemeMode::Light;
                apply_theme(ui.ctx(), self.theme_mode);
            }
            if ui
                .selectable_label(self.theme_mode == ThemeMode::Dark, s::BTN_THEME_DARK)
                .clicked()
            {
                self.theme_mode = ThemeMode::Dark;
                apply_theme(ui.ctx(), self.theme_mode);
            }
        });

        ui.add_space(10.0);
        ui.label(
            RichText::new(s::SETTINGS_STATE_PREVIEW)
                .strong()
                .color(t.ink),
        );
        ui.horizontal(|ui| {
            for (st, lbl) in [
                (PreviewDataState::Normal, s::SETTINGS_STATE_NORMAL),
                (PreviewDataState::Empty, s::SETTINGS_STATE_EMPTY),
                (PreviewDataState::Loading, s::SETTINGS_STATE_LOADING),
                (PreviewDataState::Offline, s::SETTINGS_STATE_OFFLINE),
            ] {
                if ui.selectable_label(self.data_state == st, lbl).clicked() {
                    self.data_state = st;
                }
            }
        });

        ui.add_space(10.0);
        ui.label(RichText::new(s::SETTINGS_SECURITY).strong().color(t.ink));
        ui.label(RichText::new(s::SETTINGS_SECURITY_BODY).color(t.muted));
        ui.add_space(10.0);
        ui.label(
            RichText::new(s::SETTINGS_PUBLISHING_GATE)
                .strong()
                .color(t.ink),
        );
        ui.label(RichText::new(s::SETTINGS_PUBLISHING_GATE_BODY).color(t.warning));
    }

    fn render_push_modal(&mut self, ctx: &Context, t: MossTokens) {
        let Some(row_id) = self.push_modal_row_id.clone() else {
            return;
        };
        let Some(row) = self.rows.iter().find(|r| r.id == row_id).cloned() else {
            self.push_modal_row_id = None;
            return;
        };

        let title = format!("{} {}/{}", s::PUSH_DIALOG_TITLE_PREFIX, row.owner, row.repo);
        Window::new(title)
            .collapsible(false)
            .resizable(false)
            .min_size(Vec2::new(480.0, 220.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.control_border))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.label(RichText::new(s::PUSH_DIALOG_SUBTITLE).color(t.muted));
                ui.add_space(8.0);
                ui.label(format!(
                    "{}: maintainer (fine-grained PAT)",
                    s::PUSH_FIELD_ACCOUNT
                ));
                ui.label(
                    RichText::new(format!("{}: {}", s::PUSH_FIELD_DEST_URL, row.remote_url))
                        .monospace(),
                );
                ui.label(
                    RichText::new(format!(
                        "{}: {} -> {}",
                        s::PUSH_FIELD_REF_UPDATE,
                        row.branch,
                        row.upstream
                    ))
                    .monospace(),
                );
                ui.label(
                    RichText::new(format!(
                        "{}: {} -> {}",
                        s::PUSH_FIELD_OID_CHANGE,
                        row.old_oid,
                        row.new_oid
                    ))
                    .monospace(),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        s::PUSH_OUTGOING_COMMITS,
                        row.outgoing_subjects.len()
                    ))
                    .strong(),
                );
                for subj in &row.outgoing_subjects {
                    ui.label(RichText::new(subj).monospace().color(t.muted));
                }
                if row.is_modified {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(t.warning_tint)
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(s::PUSH_WARNING_MODIFIED).color(t.warning_on_tint),
                            );
                        });
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let cancel_resp = ui.button(s::BTN_CANCEL);
                    if self.focus_cancel_on_open {
                        // PRD section 3.3: focus Cancel by default in push confirmations.
                        cancel_resp.request_focus();
                        self.focus_cancel_on_open = false;
                    }
                    if cancel_resp.clicked() {
                        self.push_modal_row_id = None;
                        self.status_note = "Push preview canceled.".to_owned();
                    }

                    let confirm_label = s::push_confirm_button_label(
                        row.outgoing_subjects.len(),
                        &row.owner,
                        &row.repo,
                        &row.branch,
                    );
                    let confirm_btn =
                        egui::Button::new(RichText::new(&confirm_label).color(t.disabled_fg))
                            .fill(t.disabled_bg);
                    let confirm_resp = ui.add_enabled(false, confirm_btn);
                    confirm_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, false, &confirm_label)
                    });
                });
            });
    }
}

impl eframe::App for RepoPilotApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_shortcuts(&ctx);
        let t = MossTokens::for_mode(self.theme_mode);
        self.render_top_chrome(ui, t);
        if self.screen == Screen::Dashboard {
            self.render_dock(ui, t);
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(t.canvas)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ui, |ui| match self.screen {
                Screen::Dashboard => self.render_dashboard(ui, t),
                Screen::Activity => self.render_activity_screen(ui, t),
                Screen::Operations => self.render_operations_screen(ui, t),
                Screen::Settings => self.render_settings_screen(ui, t),
            });
        self.render_push_modal(&ctx, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_fixture_has_500_rows_and_filter_matches_prd_examples() {
        let app = RepoPilotApp::new();
        assert_eq!(app.rows.len(), 500);
        let ahead = app
            .rows
            .iter()
            .filter(|r| app.matches_filter(r, FilterKey::Ahead))
            .count();
        let diverged = app
            .rows
            .iter()
            .filter(|r| app.matches_filter(r, FilterKey::Diverged))
            .count();
        let stale = app
            .rows
            .iter()
            .filter(|r| app.matches_filter(r, FilterKey::Stale))
            .count();
        assert_eq!(ahead, 1);
        assert_eq!(diverged, 1);
        assert_eq!(stale, 1);
    }
}
