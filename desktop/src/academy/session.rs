use std::time::Instant;

use shakmaty::{CastlingMode, Color, KnownOutcome, Outcome, Position, Role, Square};

use crate::academy::endgame_lab::evaluate_endgame_state;
use crate::academy::models::{color_from_str, EndgameGoal};
use crate::chess_util::{
    find_legal_move, move_to_san, parse_fen, pos_to_fen, split_uci, uci_to_move,
};
use crate::config::STARTING_FEN;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrainingMode {
    Walkthrough,
    Exercise,
    OpeningStudy,
    OpeningDrill,
    GuessMove,
    EndgameLive,
    TacticsPuzzle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackTone {
    Neutral,
    Good,
    Warn,
    Bad,
}

#[derive(Debug, Clone)]
pub struct SessionFeedback {
    pub tone: FeedbackTone,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct SessionPly {
    pub fen_after: String,
    pub uci: String,
    pub san: String,
    pub last_move: Option<(Square, Square)>,
}

#[derive(Debug, Clone)]
pub struct SessionArrow {
    pub from: Square,
    pub to: Square,
    pub style: String,
}

#[derive(Debug, Clone)]
pub struct SessionHighlight {
    pub square: Square,
    pub style: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndgameOutcome {
    Win,
    DrawHeld,
    DrawUnachieved,
    Loss,
}

#[derive(Debug, Clone)]
pub enum MoveResolution {
    Ignored,
    StepProgress {
        played_san: String,
        auto_reply_san: Option<String>,
    },
    StepSolved {
        played_san: String,
        first_try: bool,
    },
    WrongMove {
        played_san: String,
        hint_available: bool,
    },
    CandidateSubmitted {
        uci: String,
        san: String,
        fen_before: String,
        fen_after: String,
    },
    EndgameMoved {
        uci: String,
        san: String,
        fen_after: String,
        outcome: Option<EndgameOutcome>,
    },
}

// pure-rust state machine shared by all five academy training modes
#[derive(Debug, Clone)]
pub struct AcademyBoardSession {
    pub mode: TrainingMode,
    pub root_fen: String,
    pub current_fen: String,
    pub orientation: Color,
    pub history: Vec<SessionPly>,
    pub cursor: usize,
    pub accepted_first_moves: Vec<String>,
    pub expected_pv: Vec<String>,
    pub pv_step: usize,
    pub attempts_on_step: u32,
    pub hint_level: u8,
    pub solved: bool,
    pub failed: bool,
    pub awaiting_engine: bool,
    pub feedback: Option<SessionFeedback>,
    pub arrows: Vec<SessionArrow>,
    pub highlights: Vec<SessionHighlight>,
    pub endgame_goal: Option<EndgameGoal>,
    pub endgame_outcome: Option<EndgameOutcome>,
    pub started_at: Instant,
}

impl AcademyBoardSession {
    pub fn new(mode: TrainingMode, root_fen: &str, orientation: Color) -> Self {
        let fen = if root_fen.trim().is_empty() {
            STARTING_FEN.to_string()
        } else {
            root_fen.to_string()
        };
        Self {
            mode,
            root_fen: fen.clone(),
            current_fen: fen,
            orientation,
            history: Vec::new(),
            cursor: 0,
            accepted_first_moves: Vec::new(),
            expected_pv: Vec::new(),
            pv_step: 0,
            attempts_on_step: 0,
            hint_level: 0,
            solved: false,
            failed: false,
            awaiting_engine: false,
            feedback: None,
            arrows: Vec::new(),
            highlights: Vec::new(),
            endgame_goal: None,
            endgame_outcome: None,
            started_at: Instant::now(),
        }
    }

    pub fn load_walkthrough(fen: &str, side_to_play: &str, moves_uci: &[String]) -> Self {
        let orient = color_from_str(side_to_play);
        let mut s = Self::new(TrainingMode::Walkthrough, fen, orient);
        if let Ok(mut pos) = parse_fen(&s.root_fen) {
            for uci in moves_uci {
                let Some(mv) = uci_to_move(&pos, uci) else {
                    break;
                };
                let san = move_to_san(&pos, mv);
                let canon = mv.to_uci(CastlingMode::Standard).to_string();
                let lm = split_uci(&canon);
                pos.play_unchecked(mv);
                s.history.push(SessionPly {
                    fen_after: pos_to_fen(&pos),
                    uci: canon,
                    san,
                    last_move: lm,
                });
            }
        }
        s
    }

    pub fn load_exercise(
        mode: TrainingMode,
        fen: &str,
        orientation: Color,
        accepted_first_moves: &[String],
        expected_pv: &[String],
        prompt: Option<&str>,
    ) -> Self {
        let mut s = Self::new(mode, fen, orientation);
        s.accepted_first_moves = accepted_first_moves.to_vec();
        s.expected_pv = expected_pv.to_vec();
        if let Some(p) = prompt {
            s.feedback = Some(SessionFeedback {
                tone: FeedbackTone::Neutral,
                text: p.to_string(),
            });
        }
        s
    }

    pub fn load_endgame(fen: &str, player_color: Color, goal: EndgameGoal, key_idea: &str) -> Self {
        let mut s = Self::new(TrainingMode::EndgameLive, fen, player_color);
        s.endgame_goal = Some(goal);
        s.feedback = Some(SessionFeedback {
            tone: FeedbackTone::Neutral,
            text: key_idea.to_string(),
        });
        s
    }

    pub fn set_annotations(
        &mut self,
        arrows: &[(String, String, String)],
        highlights: &[(String, String)],
    ) {
        self.arrows = arrows
            .iter()
            .filter_map(|(f, t, st)| {
                let from = Square::from_ascii(f.as_bytes()).ok()?;
                let to = Square::from_ascii(t.as_bytes()).ok()?;
                Some(SessionArrow {
                    from,
                    to,
                    style: st.clone(),
                })
            })
            .collect();
        self.highlights = highlights
            .iter()
            .filter_map(|(sq, st)| {
                let square = Square::from_ascii(sq.as_bytes()).ok()?;
                Some(SessionHighlight {
                    square,
                    style: st.clone(),
                })
            })
            .collect();
    }

    pub fn last_move(&self) -> Option<(Square, Square)> {
        if self.cursor == 0 {
            return None;
        }
        self.history.get(self.cursor - 1).and_then(|p| p.last_move)
    }

    pub fn can_prev(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_next(&self) -> bool {
        matches!(
            self.mode,
            TrainingMode::Walkthrough | TrainingMode::OpeningStudy
        ) && self.cursor < self.history.len()
    }

    pub fn can_move_pieces(&self) -> bool {
        match self.mode {
            TrainingMode::Walkthrough | TrainingMode::OpeningStudy => false,
            TrainingMode::Exercise
            | TrainingMode::OpeningDrill
            | TrainingMode::TacticsPuzzle => !self.solved && !self.failed && !self.awaiting_engine,
            TrainingMode::GuessMove => !self.solved && !self.awaiting_engine,
            TrainingMode::EndgameLive => {
                !self.awaiting_engine
                    && self.endgame_outcome.is_none()
                    && parse_fen(&self.current_fen)
                        .map(|p| p.turn() == self.orientation)
                        .unwrap_or(false)
            }
        }
    }

    pub fn step_first(&mut self) {
        if matches!(
            self.mode,
            TrainingMode::Walkthrough | TrainingMode::OpeningStudy
        ) {
            self.cursor = 0;
            self.current_fen = self.root_fen.clone();
        }
    }

    pub fn step_prev(&mut self) {
        if matches!(
            self.mode,
            TrainingMode::Walkthrough | TrainingMode::OpeningStudy
        ) && self.cursor > 0
        {
            self.cursor -= 1;
            self.current_fen = if self.cursor == 0 {
                self.root_fen.clone()
            } else {
                self.history[self.cursor - 1].fen_after.clone()
            };
        }
    }

    pub fn step_next(&mut self) {
        if self.can_next() {
            self.cursor += 1;
            self.current_fen = self.history[self.cursor - 1].fen_after.clone();
        }
    }

    pub fn step_last(&mut self) {
        if matches!(
            self.mode,
            TrainingMode::Walkthrough | TrainingMode::OpeningStudy
        ) && !self.history.is_empty()
        {
            self.cursor = self.history.len();
            self.current_fen = self.history[self.cursor - 1].fen_after.clone();
        }
    }

    pub fn reset(&mut self) {
        self.current_fen = self.root_fen.clone();
        if !matches!(
            self.mode,
            TrainingMode::Walkthrough | TrainingMode::OpeningStudy
        ) {
            self.history.clear();
        }
        self.cursor = 0;
        self.pv_step = 0;
        self.attempts_on_step = 0;
        self.hint_level = 0;
        self.solved = false;
        self.failed = false;
        self.awaiting_engine = false;
        self.endgame_outcome = None;
        self.arrows.clear();
        self.highlights.retain(|h| h.style != "hint");
        self.started_at = Instant::now();
    }

    pub fn undo_endgame_turn(&mut self) {
        if self.mode != TrainingMode::EndgameLive || self.awaiting_engine || self.history.is_empty()
        {
            return;
        }
        let user_turn = parse_fen(&self.current_fen)
            .map(|p| p.turn() == self.orientation)
            .unwrap_or(true);
        let drop = if self.history.len() >= 2 && user_turn {
            2
        } else {
            1
        };
        let keep = self.history.len().saturating_sub(drop);
        self.history.truncate(keep);
        self.cursor = self.history.len();
        self.current_fen = self
            .history
            .last()
            .map(|p| p.fen_after.clone())
            .unwrap_or_else(|| self.root_fen.clone());
        self.endgame_outcome = None;
        self.highlights.retain(|h| h.style != "hint");
        self.feedback = Some(SessionFeedback {
            tone: FeedbackTone::Neutral,
            text: "Rewound last turn.".to_string(),
        });
    }

    pub fn reveal_hint(&mut self) -> Option<(Square, Square)> {
        let target = if self.pv_step == 0 {
            self.expected_pv
                .first()
                .or_else(|| self.accepted_first_moves.first())
        } else {
            self.expected_pv.get(self.pv_step)
        }?;
        let pair = split_uci(target)?;
        self.hint_level = self.hint_level.saturating_add(1);
        self.highlights.retain(|h| h.style != "hint");
        self.highlights.push(SessionHighlight {
            square: pair.0,
            style: "hint".to_string(),
        });
        Some(pair)
    }

    pub fn reveal_solution(&mut self) -> Option<(Square, Square)> {
        let target = if self.pv_step == 0 {
            self.expected_pv
                .first()
                .or_else(|| self.accepted_first_moves.first())
        } else {
            self.expected_pv.get(self.pv_step)
        }?;
        let pair = split_uci(target)?;
        self.hint_level = self.hint_level.saturating_add(1);
        self.highlights.retain(|h| h.style != "hint");
        self.arrows.clear();
        self.arrows.push(SessionArrow {
            from: pair.0,
            to: pair.1,
            style: "green".to_string(),
        });
        Some(pair)
    }

    pub fn submit_move(&mut self, from: Square, to: Square, promotion: Option<Role>) -> MoveResolution {
        if !self.can_move_pieces() {
            return MoveResolution::Ignored;
        }
        let Ok(mut pos) = parse_fen(&self.current_fen) else {
            return MoveResolution::Ignored;
        };
        let Some(mv) = find_legal_move(&pos, from, to, promotion) else {
            return MoveResolution::Ignored;
        };
        let san = move_to_san(&pos, mv);
        let played_uci = mv.to_uci(CastlingMode::Standard).to_string();
        let fen_before = self.current_fen.clone();

        match self.mode {
            TrainingMode::GuessMove => {
                pos.play_unchecked(mv);
                let fen_after = pos_to_fen(&pos);
                self.awaiting_engine = true;
                self.feedback = Some(SessionFeedback {
                    tone: FeedbackTone::Neutral,
                    text: format!("Evaluating {} with local Stockfish...", san),
                });
                MoveResolution::CandidateSubmitted {
                    uci: played_uci,
                    san,
                    fen_before,
                    fen_after,
                }
            }
            TrainingMode::EndgameLive => {
                pos.play_unchecked(mv);
                let fen_after = pos_to_fen(&pos);
                self.history.push(SessionPly {
                    fen_after: fen_after.clone(),
                    uci: played_uci.clone(),
                    san: san.clone(),
                    last_move: Some((from, to)),
                });
                self.cursor = self.history.len();
                self.current_fen = fen_after.clone();
                self.highlights.retain(|h| h.style != "hint");
                let outcome = self.endgame_goal.as_ref().and_then(|g| {
                    evaluate_endgame_state(&pos, g, self.orientation, self.history.len())
                });
                if let Some(ref oc) = outcome {
                    self.endgame_outcome = Some(oc.clone());
                    self.feedback = Some(endgame_outcome_feedback(oc));
                } else {
                    self.awaiting_engine = true;
                    self.feedback = Some(SessionFeedback {
                        tone: FeedbackTone::Neutral,
                        text: format!("You played {}. Engine thinking...", san),
                    });
                }
                MoveResolution::EndgameMoved {
                    uci: played_uci,
                    san,
                    fen_after,
                    outcome,
                }
            }
            TrainingMode::Exercise | TrainingMode::OpeningDrill | TrainingMode::TacticsPuzzle => {
                let is_match = if self.pv_step == 0 && !self.accepted_first_moves.is_empty() {
                    self.accepted_first_moves.iter().any(|cand| uci_matches(&played_uci, cand))
                } else if let Some(exp) = self.expected_pv.get(self.pv_step) {
                    uci_matches(&played_uci, exp)
                } else {
                    false
                };

                if !is_match {
                    self.attempts_on_step += 1;
                    self.feedback = Some(SessionFeedback {
                        tone: FeedbackTone::Bad,
                        text: format!("Not {}. Try another move or use Hint.", san),
                    });
                    return MoveResolution::WrongMove {
                        played_san: san,
                        hint_available: !self.expected_pv.is_empty()
                            || !self.accepted_first_moves.is_empty(),
                    };
                }

                // push user move
                pos.play_unchecked(mv);
                self.history.push(SessionPly {
                    fen_after: pos_to_fen(&pos),
                    uci: played_uci.clone(),
                    san: san.clone(),
                    last_move: Some((from, to)),
                });
                self.pv_step += 1;
                self.arrows.clear();
                self.highlights.retain(|h| h.style != "hint");

                // auto-play opponent reply when this puzzle/exercise continues
                let mut auto_reply_san = None;
                if self.pv_step < self.expected_pv.len() && self.pv_step % 2 == 1 {
                    let reply_uci = self.expected_pv[self.pv_step].clone();
                    if let Some(rm) = uci_to_move(&pos, &reply_uci) {
                        let rsan = move_to_san(&pos, rm);
                        let rcanon = rm.to_uci(CastlingMode::Standard).to_string();
                        let rlm = split_uci(&rcanon);
                        pos.play_unchecked(rm);
                        self.history.push(SessionPly {
                            fen_after: pos_to_fen(&pos),
                            uci: rcanon,
                            san: rsan.clone(),
                            last_move: rlm,
                        });
                        auto_reply_san = Some(rsan);
                        self.pv_step += 1;
                    }
                }

                self.cursor = self.history.len();
                self.current_fen = pos_to_fen(&pos);

                let finished = self.pv_step >= self.expected_pv.len()
                    || (self.expected_pv.len() == 1)
                    || (self.expected_pv.is_empty() && !self.accepted_first_moves.is_empty());

                if finished {
                    self.solved = true;
                    let first_try = self.attempts_on_step == 0 && self.hint_level == 0;
                    self.feedback = Some(SessionFeedback {
                        tone: FeedbackTone::Good,
                        text: format!("Solved with {}.", san),
                    });
                    MoveResolution::StepSolved {
                        played_san: san,
                        first_try,
                    }
                } else {
                    self.feedback = Some(SessionFeedback {
                        tone: FeedbackTone::Neutral,
                        text: match auto_reply_san.as_deref() {
                            Some(rs) => format!("Good move ({}). After {}, find the follow-up.", san, rs),
                            None => "Good move. Find the follow-up.".to_string(),
                        },
                    });
                    MoveResolution::StepProgress {
                        played_san: san,
                        auto_reply_san,
                    }
                }
            }
            _ => MoveResolution::Ignored,
        }
    }

    pub fn apply_engine_reply(&mut self, uci: &str) -> Option<EndgameOutcome> {
        self.awaiting_engine = false;
        let Ok(mut pos) = parse_fen(&self.current_fen) else {
            return None;
        };
        let Some(mv) = uci_to_move(&pos, uci) else {
            return None;
        };
        let san = move_to_san(&pos, mv);
        let canon = mv.to_uci(CastlingMode::Standard).to_string();
        let lm = split_uci(&canon);
        pos.play_unchecked(mv);
        let fen_after = pos_to_fen(&pos);
        self.history.push(SessionPly {
            fen_after: fen_after.clone(),
            uci: canon,
            san: san.clone(),
            last_move: lm,
        });
        self.cursor = self.history.len();
        self.current_fen = fen_after;

        let outcome = self.endgame_goal.as_ref().and_then(|g| {
            evaluate_endgame_state(&pos, g, self.orientation, self.history.len())
        });
        if let Some(ref oc) = outcome {
            self.endgame_outcome = Some(oc.clone());
            self.feedback = Some(endgame_outcome_feedback(oc));
        } else {
            self.feedback = Some(SessionFeedback {
                tone: FeedbackTone::Neutral,
                text: format!("Engine played {}. Your turn.", san),
            });
        }
        outcome
    }

    pub fn apply_terminal_engine_check(&mut self) -> Option<EndgameOutcome> {
        self.awaiting_engine = false;
        let pos = parse_fen(&self.current_fen).ok()?;
        let outcome = match pos.outcome() {
            Outcome::Known(KnownOutcome::Decisive { winner }) => {
                if winner == self.orientation {
                    Some(EndgameOutcome::Win)
                } else {
                    Some(EndgameOutcome::Loss)
                }
            }
            Outcome::Known(KnownOutcome::Draw) => match self.endgame_goal {
                Some(EndgameGoal::HoldDraw { .. }) => Some(EndgameOutcome::DrawHeld),
                _ => Some(EndgameOutcome::DrawUnachieved),
            },
            Outcome::Unknown => None,
        };
        if let Some(ref oc) = outcome {
            self.endgame_outcome = Some(oc.clone());
            self.feedback = Some(endgame_outcome_feedback(oc));
        }
        outcome
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }
}

fn uci_matches(played: &str, expected: &str) -> bool {
    if played == expected {
        return true;
    }
    played.len() >= 4
        && expected.len() == 4
        && played[..4] == expected[..4]
}

fn endgame_outcome_feedback(outcome: &EndgameOutcome) -> SessionFeedback {
    match outcome {
        EndgameOutcome::Win => SessionFeedback {
            tone: FeedbackTone::Good,
            text: "Victory! You converted the endgame.".to_string(),
        },
        EndgameOutcome::DrawHeld => SessionFeedback {
            tone: FeedbackTone::Good,
            text: "Draw held! Target defensive phase complete.".to_string(),
        },
        EndgameOutcome::DrawUnachieved => SessionFeedback {
            tone: FeedbackTone::Warn,
            text: "Game drawn, but the objective was to win. Retry to find the conversion."
                .to_string(),
        },
        EndgameOutcome::Loss => SessionFeedback {
            tone: FeedbackTone::Bad,
            text: "Position lost. Reset and try a tighter defensive or converting plan."
                .to_string(),
        },
    }
}

#[derive(Debug, Clone)]
pub struct TimedDrillSession {
    pub active: bool,
    pub finished: bool,
    pub duration_sec: u32,
    pub max_strikes: u8,
    pub puzzle_limit: Option<usize>,
    pub queue_indices: Vec<usize>,
    pub current_pos: usize,
    pub solved: usize,
    pub failed: usize,
    pub streak: usize,
    pub best_streak: usize,
    pub strikes: u8,
    pub started_at: Instant,
}

impl TimedDrillSession {
    pub fn start(duration_sec: u32, max_strikes: u8, puzzle_limit: Option<usize>, queue_len: usize) -> Self {
        Self {
            active: queue_len > 0,
            finished: queue_len == 0,
            duration_sec,
            max_strikes,
            puzzle_limit,
            queue_indices: (0..queue_len).collect(),
            current_pos: 0,
            solved: 0,
            failed: 0,
            streak: 0,
            best_streak: 0,
            strikes: 0,
            started_at: Instant::now(),
        }
    }

    pub fn remaining_sec(&self) -> f32 {
        if self.duration_sec == 0 {
            return 0.0;
        }
        let elapsed = self.started_at.elapsed().as_secs_f32();
        (self.duration_sec as f32 - elapsed).max(0.0)
    }

    pub fn check_timeout(&mut self) -> bool {
        if self.active && self.duration_sec > 0 && self.remaining_sec() <= 0.0 {
            self.active = false;
            self.finished = true;
            return true;
        }
        false
    }

    pub fn record_result(&mut self, solved: bool) {
        if !self.active {
            return;
        }
        if solved {
            self.solved += 1;
            self.streak += 1;
            self.best_streak = self.best_streak.max(self.streak);
        } else {
            self.failed += 1;
            self.streak = 0;
            self.strikes = self.strikes.saturating_add(1);
        }

        self.current_pos += 1;
        let hit_strikes = self.max_strikes > 0 && self.strikes >= self.max_strikes;
        let hit_limit = self
            .puzzle_limit
            .map(|lim| self.solved + self.failed >= lim)
            .unwrap_or(false);
        let hit_end = self.current_pos >= self.queue_indices.len();
        if hit_strikes || hit_limit || hit_end {
            self.active = false;
            self.finished = true;
        }
    }

    pub fn puzzles_per_min(&self) -> f64 {
        let mins = self.started_at.elapsed().as_secs_f64() / 60.0;
        if mins <= 0.01 {
            0.0
        } else {
            ((self.solved as f64 / mins) * 10.0).round() / 10.0
        }
    }
}
