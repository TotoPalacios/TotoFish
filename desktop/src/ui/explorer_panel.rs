use std::sync::Arc;

use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Context, RichText, Ui};

use crate::analysis::explorer::query_explorer;
use crate::db::store::Store;
use crate::models::{ExplorerMove, ExplorerResponse};
use crate::ui::charts::render_wdl_bar;
use crate::ui::theme::{palette, studio_card_elevated, studio_underline_tabs};

pub struct ExplorerWidgetState {
    pub source: String,
    pub data: Option<ExplorerResponse>,
    pub loading: bool,
    last_key: String,
    tx: Sender<(String, ExplorerResponse)>,
    rx: Receiver<(String, ExplorerResponse)>,
}

impl Default for ExplorerWidgetState {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            source: "personal".to_string(),
            data: None,
            loading: false,
            last_key: String::new(),
            tx,
            rx,
        }
    }
}

pub enum ExplorerAction {
    None,
    SelectMove(ExplorerMove),
    OpenGame { game_id: i64, ply: usize },
}

impl ExplorerWidgetState {
    pub fn invalidate(&mut self) {
        self.last_key.clear();
    }

    pub fn render(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        store: &Arc<Store>,
        fen: &str,
        action_hint: Option<&str>,
        allow_open_game: bool,
    ) -> ExplorerAction {
        let mut action = ExplorerAction::None;
        let p = palette(ctx);

        // drain completed background lookups matching current key
        while let Ok((key, resp)) = self.rx.try_recv() {
            if key == self.last_key {
                self.data = Some(resp);
                self.loading = false;
            }
        }

        let items = [
            ("personal", "Personal".to_string()),
            ("masters", "Masters".to_string()),
            ("lichess", "Club".to_string()),
        ];
        if let Some(next_src) =
            studio_underline_tabs(ui, "explorer_src_tabs", &items, self.source.as_str(), p)
        {
            if self.source != next_src {
                self.source = next_src.to_string();
            }
        }
        ui.add_space(6.0);

        let req_key = format!("{}|{}", self.source, fen);
        if self.last_key != req_key {
            self.last_key = req_key.clone();
            self.loading = true;
            let st = Arc::clone(store);
            let fen_owned = fen.to_string();
            let src_owned = self.source.clone();
            let tx = self.tx.clone();
            let ctx_clone = ctx.clone();
            std::thread::spawn(move || {
                let resp = query_explorer(&st, &fen_owned, &src_owned, None);
                let _ = tx.send((req_key, resp));
                ctx_clone.request_repaint();
            });
        }

        let total_games = self
            .data
            .as_ref()
            .map(|d| d.white + d.draws + d.black)
            .unwrap_or(0);

        ui.horizontal(|ui| {
            let label = if self.loading {
                "Loading positions...".to_string()
            } else if let Some(op) = self.data.as_ref().and_then(|d| d.opening.as_ref()) {
                format!("{} {}", op.eco, op.name)
            } else if self.source == "personal" {
                "Local SQLite database".to_string()
            } else {
                "Reference games".to_string()
            };
            ui.label(RichText::new(label).color(p.text_secondary).size(11.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} games", total_games))
                        .monospace()
                        .color(p.text_muted)
                        .size(11.0),
                );
            });
        });

        if let Some(ref data) = self.data {
            if !data.available {
                if let Some(ref err) = data.error {
                    studio_card_elevated(p).show(ui, |ui| {
                        ui.label(RichText::new(err).color(p.accent).size(11.5));
                    });
                }
            }

            if !data.moves.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt(("explorer_moves", &self.source))
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for mv in &data.moves {
                            ui.horizontal(|ui| {
                                let hint = action_hint.unwrap_or("Play move");
                                if ui
                                    .add_sized(
                                        [56.0, 22.0],
                                        egui::Button::new(
                                            RichText::new(&mv.san)
                                                .monospace()
                                                .color(p.text_primary)
                                                .strong(),
                                        ),
                                    )
                                    .on_hover_text(hint)
                                    .clicked()
                                {
                                    action = ExplorerAction::SelectMove(mv.clone());
                                }
                                ui.add_sized(
                                    [46.0, 20.0],
                                    egui::Label::new(
                                        RichText::new(mv.total.to_string())
                                            .monospace()
                                            .color(p.text_secondary)
                                            .size(11.0),
                                    ),
                                );
                                render_wdl_bar(ui, mv.white, mv.draws, mv.black, 16.0);
                            });
                        }
                    });
            } else if !self.loading {
                let msg = if self.source == "personal" {
                    "No matching reviewed positions in your local library yet."
                } else {
                    "No reference games found for this position."
                };
                ui.label(RichText::new(msg).color(p.text_muted).size(11.5));
            }

            if allow_open_game && self.source == "personal" && !data.recent_games.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("MATCHING GAMES")
                        .color(p.text_muted)
                        .size(10.5)
                        .strong(),
                );
                for g in &data.recent_games {
                    let text = format!(
                        "{} vs {}  ({} | {})",
                        g.white_player, g.black_player, g.san, g.result
                    );
                    if ui
                        .add(
                            egui::Button::new(RichText::new(text).color(p.text_primary).size(11.5))
                                .frame(false),
                        )
                        .clicked()
                    {
                        action = ExplorerAction::OpenGame {
                            game_id: g.game_id,
                            ply: g.ply,
                        };
                    }
                }
            }
        }

        action
    }
}
