pub mod curriculum;
pub mod endgame_lab;
pub mod guess_move;
pub mod models;
pub mod openings;
pub mod session;
pub mod tactics;

use crate::academy::curriculum::curriculum_lessons;
use crate::academy::endgame_lab::endgame_drills;
use crate::academy::guess_move::curated_master_games;
use crate::academy::models::AcademyOverview;
use crate::academy::tactics::tactics_puzzles;
use crate::db::store::Store;

pub fn compute_academy_overview(store: &Store) -> AcademyOverview {
    let lessons_total = curriculum_lessons().len();
    let lessons_completed = store
        .list_lesson_progress()
        .unwrap_or_default()
        .values()
        .filter(|p| p.completed)
        .count();

    let course_keys: Vec<(String, Vec<String>)> = crate::academy::openings::builtin_opening_courses()
        .iter()
        .map(|c| {
            let keys = c
                .nodes
                .iter()
                .filter(|n| n.is_user_move)
                .map(|n| n.key.clone())
                .collect();
            (c.id.clone(), keys)
        })
        .collect();
    let openings_due = store.count_all_due_opening_srs(&course_keys).unwrap_or(0);

    let master_games_total = curated_master_games().len();
    let master_games_completed = store
        .list_master_progress()
        .unwrap_or_default()
        .values()
        .filter(|p| p.completed)
        .count();

    let endgames_total = endgame_drills().len();
    let endgames_solved = store
        .list_endgame_progress()
        .unwrap_or_default()
        .values()
        .filter(|p| p.solved > 0)
        .count();

    let tactics_total = tactics_puzzles().len();
    let tactics_rating = store.get_academy_tactics_rating().unwrap_or(1200);
    let tactics_solved = store
        .list_tactics_stats()
        .unwrap_or_default()
        .values()
        .filter(|p| p.solved > 0)
        .count();

    AcademyOverview {
        lessons_completed,
        lessons_total,
        openings_due,
        master_games_completed,
        master_games_total,
        endgames_solved,
        endgames_total,
        tactics_rating,
        tactics_solved,
        tactics_total,
    }
}
