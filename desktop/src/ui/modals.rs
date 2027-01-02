use std::path::PathBuf;

use egui::{Context, RichText, Window};

use crate::chess_util::{parse_fen, pos_to_fen};
use crate::config::{BoardTheme, EngineSettings, ReviewMode};
use crate::models::EngineStatus;
use crate::ui::theme::{
    modal_open_alpha, palette, primary_button, studio_card_elevated, studio_underline_tabs,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportTab {
    ChessCom,
    Lichess,
    Pgn,
    Fen,
}

pub struct ImportModalState {
    pub open: bool,
    pub tab: ImportTab,
    pub chesscom_user: String,
    pub lichess_user: String,
    pub limit: Option<usize>,
    pub pgn_text: String,
    pub fen_text: String,
    pub busy: bool,
    pub progress: Option<String>,
    pub status: Option<String>,
    pub error: Option<String>,
}

impl ImportModalState {
    pub fn new(settings: &EngineSettings) -> Self {
        Self {
            open: false,
            tab: ImportTab::ChessCom,
            chesscom_user: if settings.default_chesscom_user.trim().is_empty() {
                "palaci0s".to_string()
            } else {
                settings.default_chesscom_user.clone()
            },
            lichess_user: settings.default_lichess_user.clone(),
            limit: Some(15),
            pgn_text: String::new(),
            fen_text: String::new(),
            busy: false,
            progress: None,
            status: None,
            error: None,
        }
    }
}

fn limit_label(limit: Option<usize>) -> String {
    match limit {
        Some(n) => format!("{} games", n),
        None => "All games".to_string(),
    }
}

const IMPORT_LIMIT_OPTIONS: [Option<usize>; 6] = [
    Some(10),
    Some(15),
    Some(30),
    Some(50),
    Some(100),
    None,
];

pub enum ImportAction {
    None,
    SyncChessCom {
        username: String,
        limit: Option<usize>,
        force: bool,
    },
    SyncLichess {
        username: String,
        limit: Option<usize>,
        force: bool,
    },
    ImportPgn { pgn_text: String },
    OpenFenDeep { fen: String },
    OpenFenSpar { fen: String },
}

pub fn render_import_modal(ctx: &Context, st: &mut ImportModalState) -> ImportAction {
    let mut action = ImportAction::None;
    let alpha_t = modal_open_alpha(ctx, "import_modal", st.open);
    let mut open = st.open;
    if !open {
        return action;
    }
    let p = palette(ctx);
    let a_u8 = (alpha_t * 255.0).round().clamp(0.0, 255.0) as u8;
    let win_fill = egui::Color32::from_rgba_unmultiplied(
        p.bg_surface.r(),
        p.bg_surface.g(),
        p.bg_surface.b(),
        a_u8,
    );
    let frame = egui::Frame::window(&ctx.global_style())
        .fill(win_fill)
        .stroke(egui::Stroke::new(1.0, p.hairline))
        .corner_radius(egui::CornerRadius::same(12));

    Window::new("Import or Open Position")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .frame(frame)
        .default_width(480.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, (1.0 - alpha_t) * 8.0))
        .show(ctx, |ui| {
            let tabs = [
                (ImportTab::ChessCom, "Chess.com".to_string()),
                (ImportTab::Lichess, "Lichess".to_string()),
                (ImportTab::Pgn, "PGN".to_string()),
                (ImportTab::Fen, "FEN".to_string()),
            ];
            if let Some(next_tab) = studio_underline_tabs(ui, "import_modal_tabs", &tabs, st.tab, p) {
                st.tab = next_tab;
                st.error = None;
                st.status = None;
            }
            ui.add_space(4.0);
            ui.separator();

            match st.tab {
                ImportTab::ChessCom => {
                    ui.label("Chess.com username");
                    ui.add(
                        egui::TextEdit::singleline(&mut st.chesscom_user)
                            .hint_text("palaci0s")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Games to sync:");
                        egui::ComboBox::from_id_salt("cc_limit")
                            .selected_text(limit_label(st.limit))
                            .show_ui(ui, |ui| {
                                for opt in IMPORT_LIMIT_OPTIONS {
                                    ui.selectable_value(&mut st.limit, opt, limit_label(opt));
                                }
                            });
                    });
                    ui.label(
                        RichText::new("Pulls standard chess games with clocks via Chess.com PubAPI.")
                            .color(p.text_muted)
                            .size(11.5),
                    );
                }
                ImportTab::Lichess => {
                    ui.label("Lichess username");
                    ui.add(
                        egui::TextEdit::singleline(&mut st.lichess_user)
                            .hint_text("username")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Games to sync:");
                        egui::ComboBox::from_id_salt("li_limit")
                            .selected_text(limit_label(st.limit))
                            .show_ui(ui, |ui| {
                                for opt in IMPORT_LIMIT_OPTIONS {
                                    ui.selectable_value(&mut st.limit, opt, limit_label(opt));
                                }
                            });
                    });
                    ui.label(
                        RichText::new("Pulls standard games with clocks and opening tags from Lichess.")
                            .color(p.text_muted)
                            .size(11.5),
                    );
                }
                ImportTab::Pgn => {
                    ui.horizontal(|ui| {
                        ui.label("Load .pgn file");
                        if ui.button("Browse...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("PGN", &["pgn", "txt"])
                                .pick_file()
                            {
                                match std::fs::read_to_string(&path) {
                                    Ok(content) => {
                                        st.pgn_text = content;
                                        st.error = None;
                                    }
                                    Err(err) => {
                                        st.error = Some(format!("Failed to read file: {}", err));
                                    }
                                }
                            }
                        }
                    });
                    ui.label("Or paste one or more PGNs");
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut st.pgn_text)
                                .font(egui::TextStyle::Monospace)
                                .desired_rows(7)
                                .desired_width(f32::INFINITY)
                                .hint_text("[Event \"Casual\"]\n\n1. e4 e5 2. Nf3 Nc6 *"),
                        );
                    });
                }
                ImportTab::Fen => {
                    ui.label("Paste FEN position");
                    ui.add(
                        egui::TextEdit::singleline(&mut st.fen_text)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .hint_text("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"),
                    );
                    ui.label(
                        RichText::new("Jump directly into MultiPV Deep Dive or play it out against Stockfish.")
                            .color(p.text_muted)
                            .size(11.5),
                    );
                }
            }

            if st.busy {
                if let Some(ref prog) = st.progress {
                    ui.add_space(6.0);
                    studio_card_elevated(p).show(ui, |ui| {
                        ui.label(RichText::new(prog).color(p.text_secondary).size(11.5));
                    });
                }
            }
            if let Some(ref err) = st.error {
                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
                    ui.label(RichText::new(err).color(p.accent).size(11.5));
                });
            }
            if let Some(ref msg) = st.status {
                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
                    ui.label(RichText::new(msg).color(p.green).size(11.5));
                });
            }

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    st.open = false;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match st.tab {
                        ImportTab::Fen => {
                            let valid = !st.fen_text.trim().is_empty();
                            if ui
                                .add_enabled(valid, primary_button("Open in Deep Dive"))
                                .clicked()
                            {
                                match parse_fen(st.fen_text.trim()) {
                                    Ok(pos) => {
                                        action = ImportAction::OpenFenDeep {
                                            fen: pos_to_fen(&pos),
                                        };
                                        st.open = false;
                                    }
                                    Err(_) => st.error = Some("Invalid FEN string.".to_string()),
                                }
                            }
                            if ui
                                .add_enabled(valid, egui::Button::new("Spar Position"))
                                .clicked()
                            {
                                match parse_fen(st.fen_text.trim()) {
                                    Ok(pos) => {
                                        action = ImportAction::OpenFenSpar {
                                            fen: pos_to_fen(&pos),
                                        };
                                        st.open = false;
                                    }
                                    Err(_) => st.error = Some("Invalid FEN string.".to_string()),
                                }
                            }
                        }
                        ImportTab::ChessCom => {
                            let can = !st.busy && !st.chesscom_user.trim().is_empty();
                            let lbl = if st.busy { "Syncing..." } else { "Sync Games" };
                            if ui.add_enabled(can, primary_button(lbl)).clicked() {
                                action = ImportAction::SyncChessCom {
                                    username: st.chesscom_user.trim().to_string(),
                                    limit: st.limit,
                                    force: false,
                                };
                            }
                            if ui
                                .add_enabled(can, egui::Button::new("Force Sync"))
                                .on_hover_text("Re-check recent archives even if already synced")
                                .clicked()
                            {
                                action = ImportAction::SyncChessCom {
                                    username: st.chesscom_user.trim().to_string(),
                                    limit: st.limit,
                                    force: true,
                                };
                            }
                        }
                        ImportTab::Lichess => {
                            let can = !st.busy && !st.lichess_user.trim().is_empty();
                            let lbl = if st.busy { "Syncing..." } else { "Sync Games" };
                            if ui.add_enabled(can, primary_button(lbl)).clicked() {
                                action = ImportAction::SyncLichess {
                                    username: st.lichess_user.trim().to_string(),
                                    limit: st.limit,
                                    force: false,
                                };
                            }
                            if ui
                                .add_enabled(can, egui::Button::new("Force Sync"))
                                .on_hover_text("Re-fetch recent games ignoring incremental cursor")
                                .clicked()
                            {
                                action = ImportAction::SyncLichess {
                                    username: st.lichess_user.trim().to_string(),
                                    limit: st.limit,
                                    force: true,
                                };
                            }
                        }
                        ImportTab::Pgn => {
                            let can = !st.busy && !st.pgn_text.trim().is_empty();
                            let lbl = if st.busy { "Importing..." } else { "Import PGN" };
                            if ui.add_enabled(can, primary_button(lbl)).clicked() {
                                action = ImportAction::ImportPgn {
                                    pgn_text: st.pgn_text.clone(),
                                };
                            }
                        }
                    }
                });
            });
        });

    if !open {
        st.open = false;
    }
    action
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Stockfish,
    Llm,
    Sparring,
}

pub struct SettingsModalState {
    pub open: bool,
    pub tab: SettingsTab,
    pub draft: EngineSettings,
    pub stockfish_path_text: String,
    pub syzygy_path_text: String,
    pub llm_api_key_text: String,
    pub sparring_cmd_text: String,
    pub installing: bool,
    pub install_progress: String,
    pub testing_llm: bool,
    pub status: Option<String>,
    pub error: Option<String>,
}

impl SettingsModalState {
    pub fn from_settings(s: &EngineSettings) -> Self {
        Self {
            open: false,
            tab: SettingsTab::Stockfish,
            draft: s.clone(),
            stockfish_path_text: s.stockfish_path.clone().unwrap_or_default(),
            syzygy_path_text: s.syzygy_path.clone().unwrap_or_default(),
            llm_api_key_text: s.llm_api_key.clone().unwrap_or_default(),
            sparring_cmd_text: s.sparring_engine_cmd.clone().unwrap_or_default(),
            installing: false,
            install_progress: String::new(),
            testing_llm: false,
            status: None,
            error: None,
        }
    }

    pub fn sync_from(&mut self, s: &EngineSettings) {
        self.draft = s.clone();
        self.stockfish_path_text = s.stockfish_path.clone().unwrap_or_default();
        self.syzygy_path_text = s.syzygy_path.clone().unwrap_or_default();
        self.llm_api_key_text = s.llm_api_key.clone().unwrap_or_default();
        self.sparring_cmd_text = s.sparring_engine_cmd.clone().unwrap_or_default();
    }

    pub fn build_settings(&self) -> EngineSettings {
        let mut s = self.draft.clone();
        s.stockfish_path = non_empty(&self.stockfish_path_text);
        s.syzygy_path = non_empty(&self.syzygy_path_text);
        s.llm_api_key = non_empty(&self.llm_api_key_text);
        s.sparring_engine_cmd = non_empty(&self.sparring_cmd_text);
        s.normalized()
    }
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub enum SettingsAction {
    None,
    Save(EngineSettings),
    InstallStockfish,
    TestLlm(EngineSettings),
}

pub fn render_settings_modal(
    ctx: &Context,
    st: &mut SettingsModalState,
    engine_status: &EngineStatus,
    data_dir: &PathBuf,
) -> SettingsAction {
    let mut action = SettingsAction::None;
    let alpha_t = modal_open_alpha(ctx, "settings_modal", st.open);
    let mut open = st.open;
    if !open {
        return action;
    }
    let p = palette(ctx);
    let a_u8 = (alpha_t * 255.0).round().clamp(0.0, 255.0) as u8;
    let win_fill = egui::Color32::from_rgba_unmultiplied(
        p.bg_surface.r(),
        p.bg_surface.g(),
        p.bg_surface.b(),
        a_u8,
    );
    let frame = egui::Frame::window(&ctx.global_style())
        .fill(win_fill)
        .stroke(egui::Stroke::new(1.0, p.hairline))
        .corner_radius(egui::CornerRadius::same(12));

    Window::new("Engine & App Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .frame(frame)
        .default_width(540.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, (1.0 - alpha_t) * 8.0))
        .show(ctx, |ui| {
            let tabs = [
                (SettingsTab::Stockfish, "Stockfish".to_string()),
                (SettingsTab::Llm, "Coach LLM".to_string()),
                (SettingsTab::Sparring, "Sparring".to_string()),
            ];
            if let Some(next_tab) = studio_underline_tabs(ui, "settings_modal_tabs", &tabs, st.tab, p)
            {
                st.tab = next_tab;
                st.status = None;
                st.error = None;
            }
            ui.add_space(4.0);
            ui.separator();

            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                match st.tab {
                    SettingsTab::Stockfish => {
                        studio_card_elevated(p).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if engine_status.available {
                                    ui.label(RichText::new("READY").color(p.green).strong().size(11.0));
                                    ui.label(
                                        engine_status
                                            .name
                                            .as_deref()
                                            .unwrap_or("Stockfish"),
                                    );
                                } else {
                                    ui.label(RichText::new("MISSING").color(p.accent).strong().size(11.0));
                                    ui.label("Stockfish not detected");
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let label = if st.installing {
                                        "Installing..."
                                    } else {
                                        "Auto-Download Stockfish"
                                    };
                                    if ui
                                        .add_enabled(!st.installing, egui::Button::new(label))
                                        .clicked()
                                    {
                                        action = SettingsAction::InstallStockfish;
                                    }
                                });
                            });
                            if let Some(ref ep) = engine_status.path {
                                ui.label(RichText::new(ep).monospace().color(p.text_muted).size(10.5));
                            }
                            if st.installing && !st.install_progress.is_empty() {
                                ui.label(RichText::new(&st.install_progress).color(p.text_secondary).size(11.0));
                            }
                        });

                        ui.add_space(6.0);
                        ui.label("Stockfish binary path (optional override)");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut st.stockfish_path_text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(370.0)
                                    .hint_text("Auto-detect from PATH or app data dir"),
                            );
                            if ui.button("Browse...").clicked() {
                                if let Some(p) = rfd::FileDialog::new().pick_file() {
                                    st.stockfish_path_text = p.to_string_lossy().to_string();
                                }
                            }
                        });

                        ui.label("Syzygy tablebase directory (optional)");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut st.syzygy_path_text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(370.0)
                                    .hint_text("Folder containing .rtbw / .rtbz files"),
                            );
                            if ui.button("Browse...").clicked() {
                                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                    st.syzygy_path_text = p.to_string_lossy().to_string();
                                }
                            }
                        });

                        ui.add_space(4.0);
                        egui::Grid::new("sf_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                            ui.label("Review speed preset");
                            egui::ComboBox::from_id_salt("set_rev_mode")
                                .selected_text(format!(
                                    "{} - {}",
                                    st.draft.review_mode.label(),
                                    st.draft.review_mode.hint()
                                ))
                                .show_ui(ui, |ui| {
                                    for m in ReviewMode::ALL {
                                        ui.selectable_value(
                                            &mut st.draft.review_mode,
                                            m,
                                            format!("{} - {}", m.label(), m.hint()),
                                        );
                                    }
                                });
                            ui.end_row();

                            ui.label("Default review depth");
                            ui.add(egui::DragValue::new(&mut st.draft.review_depth).range(6..=36));
                            ui.end_row();

                            ui.label("Parallel review workers");
                            ui.add(egui::DragValue::new(&mut st.draft.review_workers).range(1..=32));
                            ui.end_row();

                            ui.label("Engine threads (Deep Dive)");
                            ui.add(egui::DragValue::new(&mut st.draft.threads).range(1..=128));
                            ui.end_row();

                            ui.label("Hash size (MB)");
                            ui.add(egui::DragValue::new(&mut st.draft.hash_mb).range(16..=65536).speed(16));
                            ui.end_row();

                            ui.label("Deep Dive depth");
                            ui.add(egui::DragValue::new(&mut st.draft.deep_depth).range(10..=50));
                            ui.end_row();

                            ui.label("Deep Dive MultiPV");
                            ui.add(egui::DragValue::new(&mut st.draft.deep_multipv).range(1..=5));
                            ui.end_row();

                            ui.label("Board theme");
                            egui::ComboBox::from_id_salt("set_board_theme")
                                .selected_text(st.draft.board_theme.label())
                                .show_ui(ui, |ui| {
                                    for t in BoardTheme::ALL {
                                        ui.selectable_value(&mut st.draft.board_theme, t, t.label());
                                    }
                                });
                            ui.end_row();

                            ui.label("Sound effects");
                            ui.checkbox(&mut st.draft.sound_muted, "Mute audio");
                            ui.end_row();
                        });

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Local data directory: {}", data_dir.display()))
                                .monospace()
                                .color(p.text_muted)
                                .size(10.5),
                        );
                    }
                    SettingsTab::Llm => {
                        ui.label(
                            RichText::new("Optional off-by-default narrator layered over verified Stockfish PVs.")
                                .color(p.text_secondary)
                                .size(11.5),
                        );
                        ui.checkbox(&mut st.draft.llm_enabled, "Enable Coach LLM");
                        ui.checkbox(
                            &mut st.draft.llm_auto_key_moments,
                            "Auto-narrate top 5 key moments during game review",
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Provider:");
                            egui::ComboBox::from_id_salt("llm_provider")
                                .selected_text(&st.draft.llm_provider)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut st.draft.llm_provider, "ollama".to_string(), "ollama");
                                    ui.selectable_value(&mut st.draft.llm_provider, "openai".to_string(), "openai");
                                });
                        });
                        ui.label("Base URL");
                        ui.add(
                            egui::TextEdit::singleline(&mut st.draft.llm_base_url)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY),
                        );
                        ui.label("Model");
                        ui.add(
                            egui::TextEdit::singleline(&mut st.draft.llm_model)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY),
                        );
                        ui.label("API key (OpenAI-compatible only)");
                        ui.add(
                            egui::TextEdit::singleline(&mut st.llm_api_key_text)
                                .password(true)
                                .desired_width(f32::INFINITY)
                                .hint_text("Optional (or OPENAI_API_KEY env var)"),
                        );
                        ui.add_space(6.0);
                        let lbl = if st.testing_llm { "Testing..." } else { "Test Connection" };
                        if ui.add_enabled(!st.testing_llm, egui::Button::new(lbl)).clicked() {
                            action = SettingsAction::TestLlm(st.build_settings());
                        }
                    }
                    SettingsTab::Sparring => {
                        ui.label(
                            RichText::new("Conversion sparring runs on an isolated UCI process so reviews and Deep Dive stay unaffected.")
                                .color(p.text_secondary)
                                .size(11.5),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Default Elo Strength:");
                            ui.add(egui::Slider::new(&mut st.draft.sparring_elo, 200..=3190));
                        });
                        ui.add_space(4.0);
                        ui.label("Optional custom UCI sparring command (e.g. Maia / lc0)");
                        ui.add(
                            egui::TextEdit::singleline(&mut st.sparring_cmd_text)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY)
                                .hint_text("lc0 --weights=maia-1500.pb.gz"),
                        );
                        ui.add_space(6.0);
                        ui.label("Default Chess.com username");
                        ui.text_edit_singleline(&mut st.draft.default_chesscom_user);
                        ui.label("Default Lichess username");
                        ui.text_edit_singleline(&mut st.draft.default_lichess_user);
                    }
                }
            });

            if let Some(ref err) = st.error {
                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
                    ui.label(RichText::new(err).color(p.accent).size(11.5));
                });
            }
            if let Some(ref msg) = st.status {
                ui.add_space(6.0);
                studio_card_elevated(p).show(ui, |ui| {
                    ui.label(RichText::new(msg).color(p.green).size(11.5));
                });
            }

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Close").clicked() {
                    st.open = false;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(primary_button("Save Settings")).clicked() {
                        action = SettingsAction::Save(st.build_settings());
                    }
                });
            });
        });

    if !open {
        st.open = false;
    }
    action
}
