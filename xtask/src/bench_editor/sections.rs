//! What isn't a case of keys: how long starting takes, and what memory features keep.

use std::{fs, path::Path, process::Command, time::Duration};

use super::{
    cases, generate, median, press, pty::Wait, selected, time, Options, Setup, Table, MIN_REPEATS,
};
use crate::DynError;

/// Empties the system's cache of files, where that is allowed.
fn drop_caches() -> bool {
    let _ = Command::new("sync").status();
    fs::write("/proc/sys/vm/drop_caches", "3").is_ok()
}

/// What is started on: its name, the data, the argument and the text that shows it is up.
pub const STARTS: [(&str, cases::Data, &str, &str); 3] = [
    (
        "a file",
        ("rust", generate::rust_repository),
        "main.rs",
        "rustmarker",
    ),
    (
        "a folder",
        ("large", generate::large_files),
        ".",
        "Start typing",
    ),
    (
        "a repository root",
        ("files", generate::many_files),
        ".",
        "Start typing",
    ),
];

/// From the command to the text on the screen.
pub fn startup(options: &Options, table: &Table) -> Result<(), DynError> {
    let selected = |what: &str| selected(options, "startup", &format!("startup: {what}"));
    if !STARTS.iter().any(|start| selected(start.0)) {
        return Ok(());
    }
    table.header(
        "Startup",
        ["what", "cache"],
        &["first byte", "text shown"],
        options.binaries.len(),
    );
    for (what, data, arg, text) in STARTS.into_iter().filter(|start| selected(start.0)) {
        for cold in [false, true] {
            let mut cells = vec![what.to_string(), if cold { "cold" } else { "warm" }.into()];
            for binary in &options.binaries {
                let setup = Setup {
                    data,
                    config: "",
                    server: None,
                    copies: &[],
                    dashboard: true,
                };
                let mut measures = Vec::new();
                // the first warm run only fills the cache
                for run in 0..=options.repeat {
                    let prepared = setup.prepare(options)?;
                    if cold && !drop_caches() {
                        break;
                    }
                    let mut vx = prepared.start(binary, &[arg.to_string()])?;
                    let measure = vx.measure_start(&Wait {
                        text: Some(text),
                        settle: Duration::from_millis(150),
                        exit: false,
                    });
                    if run == 0 {
                        eprintln!("startup, {what}:\n{}", vx.screen());
                    } else {
                        measures.push(measure);
                    }
                }
                cells.push(time(median(
                    measures.iter().filter_map(|m| m.frame).collect(),
                )));
                cells.push(time(median(
                    measures.iter().filter_map(|m| m.done).collect(),
                )));
            }
            table.row(&cells);
        }
    }
    Ok(())
}

pub fn memory(options: &Options, table: &Table) -> Result<(), DynError> {
    let features: Vec<_> = cases::features()
        .into_iter()
        .filter(|f| selected(options, "memory", &format!("memory: {}", f.name)))
        .collect();
    if features.is_empty() {
        return Ok(());
    }
    table.header(
        "Memory (resident)",
        ["feature", ""],
        &["start", "after 1", "after 6", "kept"],
        options.binaries.len(),
    );
    for feature in features {
        let mut cells = vec![feature.name.to_string(), String::new()];
        for binary in &options.binaries {
            let mut runs = Vec::new();
            for run in 0..options.repeat.min(MIN_REPEATS) {
                eprintln!("memory, {}, run {}", feature.name, run + 1);
                runs.push(resident(options, &feature, binary)?);
            }
            // each column's own median
            let median = |column: usize| {
                let mut values: Vec<u64> = runs.iter().filter_map(|run| run[column]).collect();
                values.sort();
                values.get(values.len() / 2).copied()
            };
            let [start, once, after] = [0, 1, 2].map(median);
            let size = |kib: Option<u64>| match kib {
                Some(kib) => format!("{:.0} MB", kib as f64 / 1024.0),
                None => "-".into(),
            };
            cells.extend([size(start), size(once), size(after)]);
            cells.push(match (start, after) {
                (Some(start), Some(after)) => {
                    format!("{:+.0} MB", (after as f64 - start as f64) / 1024.0)
                }
                _ => "-".into(),
            });
        }
        table.row(&cells);
    }
    Ok(())
}

/// Resident KiB at the start, after the feature was used once, and after five times more.
fn resident(
    options: &Options,
    feature: &cases::Feature,
    binary: &Path,
) -> Result<[Option<u64>; 3], DynError> {
    let setup = Setup {
        data: feature.data,
        config: "",
        server: None,
        copies: &[],
        dashboard: false,
    };
    let run = setup.prepare(options)?;
    let args: Vec<String> = (!feature.file.is_empty())
        .then(|| feature.file.to_string())
        .into_iter()
        .collect();
    let mut vx = run.start(binary, &args)?;
    vx.measure_start(&Wait {
        text: (!feature.ready.is_empty()).then_some(feature.ready),
        settle: Duration::from_millis(1000),
        exit: false,
    });
    let start = vx.rss();
    let mut once = None;
    for round in 0..6 {
        press(&mut vx, &feature.open)?;
        press(&mut vx, &feature.close)?;
        if round == 0 {
            once = vx.rss();
        }
    }
    Ok([start, once, vx.rss()])
}
