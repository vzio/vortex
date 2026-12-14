//! The daily kata set of `:practice daily`: five exercises for today, computed from the exercises
//! and the progress alone. Nothing is saved, so the set needs no state: the same inputs give the
//! same set.
//!
//! The rules, in [`daily_set`]:
//!
//! - **While some exercise is unsolved** the set is the next [`DAILY_SIZE`] unsolved exercises in
//!   curriculum order. If fewer than that are unsolved, the set is filled up with a draw (see
//!   below) over the solved exercises that are not in it yet.
//! - **Once every exercise is solved** the set is drawn from the date: a seeded generator
//!   (splitmix64, written out here so that the result is the same on every machine and every
//!   Rust version) picks exercises one at a time, without replacement, at most one per chapter,
//!   each with a weight by kind (learn 1, apply 2, combine 4, challenge 6) so that the harder
//!   exercises come up more often. It stops at [`DAILY_SIZE`] exercises or when no chapter is
//!   left. The same day gives the same set, and the next day almost always another.
//!
//! The set is returned as indices into the exercises, in curriculum order.

use super::exercise::{Exercise, Kind};
use super::progress::{Progress, Status};

/// How many exercises a day has.
pub const DAILY_SIZE: usize = 5;

/// The days between 0001-01-01 (day 1 of the common era) and 1970-01-01.
const DAYS_FROM_CE_TO_EPOCH: i32 = 719_163;

/// The local date of today, as days since 1970-01-01.
pub fn today() -> i64 {
    use chrono::Datelike;
    i64::from(chrono::Local::now().date_naive().num_days_from_ce() - DAYS_FROM_CE_TO_EPOCH)
}

/// `14 Dec 2026` for a day (days since 1970-01-01).
pub fn date_text(day: i64) -> String {
    i32::try_from(day)
        .ok()
        .and_then(|day| day.checked_add(DAYS_FROM_CE_TO_EPOCH))
        .and_then(chrono::NaiveDate::from_num_days_from_ce_opt)
        .map_or_else(
            || day.to_string(),
            |date| date.format("%-d %b %Y").to_string(),
        )
}

/// Whether some exercise is not solved yet (the set is then the next unsolved ones).
pub fn is_incomplete(exercises: &[Exercise], progress: &Progress) -> bool {
    exercises
        .iter()
        .any(|exercise| progress.status(exercise) == Status::Unsolved)
}

/// The exercises of the day, as ascending indices into `exercises`. `day` is the local date in
/// days since 1970-01-01.
pub fn daily_set(exercises: &[Exercise], progress: &Progress, day: i64) -> Vec<usize> {
    let mut set: Vec<usize> = exercises
        .iter()
        .enumerate()
        .filter(|(_, exercise)| progress.status(exercise) == Status::Unsolved)
        .map(|(index, _)| index)
        .take(DAILY_SIZE)
        .collect();
    if set.len() < DAILY_SIZE {
        let pool: Vec<usize> = (0..exercises.len())
            .filter(|index| !set.contains(index))
            .collect();
        set.extend(draw(exercises, &pool, DAILY_SIZE - set.len(), day));
    }
    set.sort_unstable();
    set
}

fn weight(kind: Kind) -> u64 {
    match kind {
        Kind::Learn => 1,
        Kind::Apply => 2,
        Kind::Combine => 4,
        Kind::Challenge => 6,
    }
}

/// The next output of splitmix64.
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Up to `count` indices out of `pool`, weighted by kind, without replacement, at most one per
/// chapter, seeded by `day`.
fn draw(exercises: &[Exercise], pool: &[usize], count: usize, day: i64) -> Vec<usize> {
    let mut state = day as u64;
    let mut pool = pool.to_vec();
    let mut chosen: Vec<usize> = Vec::new();
    while chosen.len() < count {
        let total: u64 = pool.iter().map(|&i| weight(exercises[i].kind)).sum();
        if total == 0 {
            break;
        }
        let mut roll = splitmix64(&mut state) % total;
        let position = pool
            .iter()
            .position(|&i| {
                let weight = weight(exercises[i].kind);
                if roll < weight {
                    true
                } else {
                    roll -= weight;
                    false
                }
            })
            .expect("the roll is below the total weight");
        let picked = pool[position];
        chosen.push(picked);
        let chapter = exercises[picked].chapter.as_str();
        pool.retain(|&i| exercises[i].chapter != chapter);
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exercise(id: &str, kind: Kind) -> Exercise {
        let mut exercise = Exercise::for_test(id, "wd");
        exercise.kind = kind;
        exercise
    }

    /// `chapters` chapters of one exercise of each kind.
    fn curriculum(chapters: usize) -> Vec<Exercise> {
        let mut all = Vec::new();
        for chapter in 0..chapters {
            for (n, kind) in [Kind::Learn, Kind::Apply, Kind::Combine, Kind::Challenge]
                .into_iter()
                .enumerate()
            {
                all.push(exercise(&format!("c{chapter:02}/{:02}-x", n + 1), kind));
            }
        }
        all
    }

    fn solve_all(exercises: &[Exercise]) -> Progress {
        let mut progress = Progress::default();
        for exercise in exercises {
            progress.record(&exercise.id, exercise.par());
        }
        progress
    }

    #[test]
    fn incomplete_is_the_next_unsolved_in_order() {
        let exercises = curriculum(4);
        let mut progress = Progress::default();
        assert_eq!(daily_set(&exercises, &progress, 100), [0, 1, 2, 3, 4]);
        progress.record(&exercises[1].id, 9);
        progress.record(&exercises[3].id, 1);
        assert_eq!(daily_set(&exercises, &progress, 100), [0, 2, 4, 5, 6]);
        // the same whatever the day
        assert_eq!(daily_set(&exercises, &progress, 7), [0, 2, 4, 5, 6]);
    }

    #[test]
    fn fewer_than_five_unsolved_are_filled_with_solved_ones() {
        let exercises = curriculum(4);
        let mut progress = Progress::default();
        for exercise in &exercises[..14] {
            progress.record(&exercise.id, 9);
        }
        // 14 and 15 are unsolved
        let set = daily_set(&exercises, &progress, 42);
        assert_eq!(set.len(), DAILY_SIZE);
        assert!(set.contains(&14) && set.contains(&15));
        assert!(set.windows(2).all(|w| w[0] < w[1]), "ascending: {set:?}");
        assert_eq!(set, daily_set(&exercises, &progress, 42));
    }

    #[test]
    fn complete_is_deterministic_for_a_day_and_changes_with_it() {
        let exercises = curriculum(8);
        let progress = solve_all(&exercises);
        let set = daily_set(&exercises, &progress, 20_000);
        assert_eq!(set, daily_set(&exercises, &progress, 20_000));
        assert_eq!(set.len(), DAILY_SIZE);
        for day in 20_000..20_060 {
            assert_ne!(
                daily_set(&exercises, &progress, day),
                daily_set(&exercises, &progress, day + 1),
                "day {day}"
            );
        }
    }

    #[test]
    fn complete_has_one_exercise_per_chapter() {
        let exercises = curriculum(8);
        let progress = solve_all(&exercises);
        for day in 0..200 {
            let set = daily_set(&exercises, &progress, day);
            let mut chapters: Vec<&str> =
                set.iter().map(|&i| exercises[i].chapter.as_str()).collect();
            chapters.sort_unstable();
            chapters.dedup();
            assert_eq!(chapters.len(), DAILY_SIZE, "day {day}");
            assert!(set.windows(2).all(|w| w[0] < w[1]));
        }
        // fewer chapters than the size: one each
        let exercises = curriculum(3);
        let progress = solve_all(&exercises);
        assert_eq!(daily_set(&exercises, &progress, 5).len(), 3);
        assert!(daily_set(&[], &Progress::default(), 5).is_empty());
    }

    #[test]
    fn harder_kinds_are_drawn_more_often() {
        let exercises = curriculum(8);
        let progress = solve_all(&exercises);
        let (mut easy, mut hard) = (0, 0);
        for day in 0..1000 {
            for index in daily_set(&exercises, &progress, day) {
                match exercises[index].kind {
                    Kind::Learn => easy += 1,
                    Kind::Combine | Kind::Challenge => hard += 1,
                    Kind::Apply => {}
                }
            }
        }
        assert!(hard > 2 * easy, "hard {hard}, learn {easy}");
    }

    #[test]
    fn dates_read_like_14_dec_2026() {
        assert_eq!(date_text(0), "1 Jan 1970");
        assert_eq!(date_text(20_801), "14 Dec 2026");
    }
}
