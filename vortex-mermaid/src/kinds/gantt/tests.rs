use crate::{draw, Charset, Options};

fn render(source: &str, width: usize, charset: Charset) -> String {
    match draw(source, &Options { width, charset }) {
        Ok(drawing) => drawing.to_text(),
        Err(error) => error.to_string(),
    }
}

fn boxes(source: &str) -> String {
    render(source, 60, Charset::Boxes)
}

const PLAN: &str = "gantt
  title Plan
  excludes weekends
  section Build
  Design :done, a, 2024-01-01, 4d
  Code   :crit, active, b, after a, 3d
  Ship   :milestone, after b, 0d";

#[test]
fn a_chart_with_states_and_a_weekend() {
    assert_eq!(
        boxes(PLAN),
        "\
Plan

2024          Jan 02   Jan 04  Jan 06   Jan 08  Jan 10
          ────┬────────┬───────┬────────┬───────┬
Build
  Design  ░░░░░░░░░░░░░░░░░                       Jan 01  4d
  ! Code                   ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓  Jan 05  3d
  Ship                                         *  Jan 10

█ planned   ░ done   ▓ active   ! critical   * milestone
excluded: weekends
"
    );
    assert!(render(PLAN, 60, Charset::Ascii).is_ascii());
}

#[test]
fn narrow_charts_put_the_names_above_the_bars() {
    assert_eq!(
        render(
            "gantt\nA rather long task name :2024-01-01, 2d\n数据库迁移 :2d",
            30,
            Charset::Boxes
        ),
        "\
\x20 2024
        Jan 02      Jan 04
  ──────┬───────────┬──────
A rather long task name
  ████████████              2d
数据库迁移
              ████████████  2d
"
    );
}

#[test]
fn references_reach_forward() {
    let source = "gantt\ndateFormat HH:mm\nfirst :a, after b, 1h\nsecond :b, 10:00, 1h\nthird :10:00, until a";
    assert!(!boxes(source).contains("line"), "{}", boxes(source));
}

#[test]
fn what_is_wrong_says_where() {
    for (source, error) in [
        ("A :3d", "line 2: the first task needs a start date"),
        (
            "A :2024-1-05, 3d",
            "line 2: `2024-1-05` is no date in `YYYY-MM-DD`",
        ),
        ("A :after z, 3d", "line 2: no task has the id `z`"),
        (
            "A :a, after b, 3d\nB :b, after a, 3d",
            "line 2: the tasks wait for each other",
        ),
        (
            "A :2024-01-01, 3dX",
            "line 2: `3dX` is no duration and no date in `YYYY-MM-DD`",
        ),
        (
            "A :2024-01-02, 2024-01-01",
            "line 2: the task ends before it starts",
        ),
        (
            "A :2024-01-01, 999999999y",
            "line 2: `999999999y` ends after the year 9999",
        ),
        (
            "excludes monday, tuesday, wednesday, thursday, friday, saturday, sunday\nA :2024-01-01, 1d",
            "line 3: too many days to look through for exclusions",
        ),
        ("nonsense", "line 2: unknown statement `nonsense`"),
    ] {
        assert_eq!(boxes(&format!("gantt\n{source}")), error);
    }
}

#[test]
fn garbage_and_extremes_do_not_panic() {
    for source in [
        "gantt",
        "gantt\n:",
        "gantt\ntitle\nsection",
        "gantt\nA :0000-01-01, 9999-12-31\nB :0000-01-01, 1ms",
        "gantt\ntickInterval 1millisecond\nA :2000-01-01, 100y",
        "gantt\ndateFormat X\nA :-999999999999999, 1d",
        "gantt\ndateFormat [\nA :[, ]",
        "gantt\naxisFormat %\nA :2024-01-01, 1d\nvert :vert, 2024-01-01, 1d",
    ] {
        for width in [0, 10, 200] {
            render(source, width, Charset::Boxes);
        }
    }
}
