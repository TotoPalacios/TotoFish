use serde::{Deserialize, Serialize};
use shakmaty::{Color, Square};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CurriculumTier {
    Foundations,
    TacticalCore,
    PawnStructures,
    TournamentMastery,
}

impl CurriculumTier {
    pub const ALL: [CurriculumTier; 4] = [
        Self::Foundations,
        Self::TacticalCore,
        Self::PawnStructures,
        Self::TournamentMastery,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Foundations => "Tier 1: Foundations",
            Self::TacticalCore => "Tier 2: Strategic & Tactical Core",
            Self::PawnStructures => "Tier 3: Pawn Structures",
            Self::TournamentMastery => "Tier 4: Tournament Mastery",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Foundations => "Foundations",
            Self::TacticalCore => "Strategic Core",
            Self::PawnStructures => "Pawn Structures",
            Self::TournamentMastery => "Mastery",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardAnnotation {
    pub arrows: Vec<(String, String, String)>, // (from_sq, to_sq, style)
    pub highlights: Vec<(String, String)>,     // (sq, style)
}

impl BoardAnnotation {
    pub fn parsed_arrows(&self) -> Vec<(Square, Square, String)> {
        self.arrows
            .iter()
            .filter_map(|(f, t, s)| {
                let from = Square::from_ascii(f.as_bytes()).ok()?;
                let to = Square::from_ascii(t.as_bytes()).ok()?;
                Some((from, to, s.clone()))
            })
            .collect()
    }

    pub fn parsed_highlights(&self) -> Vec<(Square, String)> {
        self.highlights
            .iter()
            .filter_map(|(sq, s)| {
                let parsed = Square::from_ascii(sq.as_bytes()).ok()?;
                Some((parsed, s.clone()))
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LessonStepKind {
    Walkthrough,
    Exercise,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LessonStep {
    pub id: String,
    pub title: String,
    pub kind: LessonStepKind,
    pub fen: String,
    pub side_to_play: String, // "white" or "black"
    pub commentary: String,
    pub walkthrough_uci: Vec<String>,
    pub prompt: Option<String>,
    pub accepted_first_moves: Vec<String>,
    pub follow_up_pv: Vec<String>,
    pub hint: Option<String>,
    pub solution_note: Option<String>,
    pub annotation: BoardAnnotation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lesson {
    pub id: String,
    pub tier: CurriculumTier,
    pub order: u8,
    pub title: String,
    pub subtitle: String,
    pub theory_summary: String,
    pub takeaways: Vec<String>,
    pub steps: Vec<LessonStep>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LessonProgress {
    pub lesson_id: String,
    pub completed_steps: usize,
    pub total_steps: usize,
    pub completed: bool,
    pub best_accuracy: f64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningLineNode {
    pub key: String,
    pub line_name: String,
    pub fen: String,
    pub move_uci: String,
    pub move_san: String,
    pub next_fen: String,
    pub strategic_idea: String,
    pub plan_arrows: Vec<(String, String, String)>,
    pub plan_highlights: Vec<(String, String)>,
    pub depth_ply: usize,
    pub is_user_move: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningCourse {
    pub id: String,
    pub name: String,
    pub color: String, // "white" or "black"
    pub summary: String,
    pub root_fen: String,
    pub is_custom: bool,
    pub custom_rep_id: Option<i64>,
    pub nodes: Vec<OpeningLineNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningSrsState {
    pub course_id: String,
    pub node_key: String,
    pub reps: i32,
    pub interval_days: f64,
    pub ease_factor: f64,
    pub lapses: i32,
    pub due_at: Option<String>,
    pub last_reviewed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateCheckpoint {
    pub ply: usize,
    pub fen: String,
    pub prompt: String,
    pub master_uci: String,
    pub master_san: String,
    pub bonus_ucis: Vec<String>,
    pub reveal_note: String,
    pub plan_arrows: Vec<(String, String, String)>,
    pub theme_tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MasterGameStudy {
    pub id: String,
    pub title: String,
    pub theme: String,
    pub difficulty: String,
    pub focus_color: String, // "white" or "black"
    pub white_label: String,
    pub black_label: String,
    pub result: String,
    pub summary: String,
    pub pgn: String,
    pub start_ply: usize,
    pub checkpoints: Vec<CandidateCheckpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateScore {
    pub checkpoint_ply: usize,
    pub played_uci: String,
    pub played_san: String,
    pub master_uci: String,
    pub master_san: String,
    pub is_master_move: bool,
    pub is_bonus_move: bool,
    pub points: u32,
    pub win_loss_pct: f64,
    pub engine_best_uci: Option<String>,
    pub engine_best_san: Option<String>,
    pub eval_after_cp: Option<i32>,
    pub eval_after_mate: Option<i32>,
    pub eval_before_cp: Option<i32>,
    pub eval_before_mate: Option<i32>,
    pub used_engine: bool,
    pub feedback: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MasterGameProgress {
    pub game_id: String,
    pub best_score: u32,
    pub max_score: u32,
    pub checkpoints_done: usize,
    pub completed: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EndgameCategory {
    KingAndPawn,
    RookEndgames,
    MinorPieces,
    OppositeBishops,
    QueenVsPawn,
    Fortresses,
}

impl EndgameCategory {
    pub const ALL: [EndgameCategory; 6] = [
        Self::KingAndPawn,
        Self::RookEndgames,
        Self::MinorPieces,
        Self::OppositeBishops,
        Self::QueenVsPawn,
        Self::Fortresses,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::KingAndPawn => "King & Pawn",
            Self::RookEndgames => "Rook Endgames",
            Self::MinorPieces => "Minor Pieces",
            Self::OppositeBishops => "Opposite Bishops",
            Self::QueenVsPawn => "Queen vs Pawn",
            Self::Fortresses => "Fortresses",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndgameGoal {
    Win,
    HoldDraw { target_plies: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndgameDrill {
    pub id: String,
    pub category: EndgameCategory,
    pub title: String,
    pub difficulty: String,
    pub fen: String,
    pub player_color: String, // "white" or "black"
    pub goal: EndgameGoal,
    pub key_idea: String,
    pub hint_uci: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EndgameProgress {
    pub drill_id: String,
    pub attempts: usize,
    pub solved: usize,
    pub best_moves: Option<i32>,
    pub last_result: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TacticMotif {
    Pin,
    Fork,
    Skewer,
    DiscoveredAttack,
    ForcingSequence,
    MatingPattern,
}

impl TacticMotif {
    pub const ALL: [TacticMotif; 6] = [
        Self::Pin,
        Self::Fork,
        Self::Skewer,
        Self::DiscoveredAttack,
        Self::ForcingSequence,
        Self::MatingPattern,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pin => "pin",
            Self::Fork => "fork",
            Self::Skewer => "skewer",
            Self::DiscoveredAttack => "discovered_attack",
            Self::ForcingSequence => "forcing_sequence",
            Self::MatingPattern => "mating_pattern",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pin => "Pin",
            Self::Fork => "Fork",
            Self::Skewer => "Skewer",
            Self::DiscoveredAttack => "Discovered Attack",
            Self::ForcingSequence => "Forcing Sequence",
            Self::MatingPattern => "Mating Pattern",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TacticsPuzzle {
    pub id: String,
    pub motif: TacticMotif,
    pub title: String,
    pub rating: i32,
    pub fen: String,
    pub solution_pv: Vec<String>,
    pub prompt: String,
    pub explanation: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TacticsPuzzleStat {
    pub puzzle_id: String,
    pub attempts: usize,
    pub solved: usize,
    pub best_ms: Option<u64>,
    pub last_attempt_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimedDrillRun {
    pub id: i64,
    pub motif: String,
    pub duration_sec: u32,
    pub solved: usize,
    pub failed: usize,
    pub rating_after: i32,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AcademyOverview {
    pub lessons_completed: usize,
    pub lessons_total: usize,
    pub openings_due: usize,
    pub master_games_completed: usize,
    pub master_games_total: usize,
    pub endgames_solved: usize,
    pub endgames_total: usize,
    pub tactics_rating: i32,
    pub tactics_solved: usize,
    pub tactics_total: usize,
}

pub fn color_from_str(s: &str) -> Color {
    if s.eq_ignore_ascii_case("black") {
        Color::Black
    } else {
        Color::White
    }
}
