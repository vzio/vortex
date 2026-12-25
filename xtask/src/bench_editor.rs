//! `cargo xtask bench-editor`: the real `vx` in a pseudo terminal on hard cases, and a table of
//! how long it takes to answer each key, to compare two versions.
//!
//! `frame` is from the key to the first byte of output; `held` the longest stretch in which the
//! main thread was at work after it (running, or asleep on anything but events and locks, seen
//! about every half millisecond in `/proc`; Linux only); `done` until the output rested for
//! 150 ms or the awaited text showed. A wait of the main thread on a lock doesn't count as work.
//! A row marked `!` is above 16 ms; one marked `?` didn't show what was expected on screen.

mod cases;
mod generate;
pub mod lsp;
mod pty;
mod sections;

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use cases::{Case, Step};
use pty::{Measure, Vx, Wait};

use crate::DynError;

/// One frame at 60 Hz.
const SLOW: Duration = Duration::from_millis(16);
/// The screen didn't show what the step expects.
const UNEXPECTED: &str = "not as expected";
/// A case is run this often at least, when `--repeat` allows it.
const MIN_REPEATS: usize = 3;
/// Further runs stop once a case has taken this long.
const BUDGET: Duration = Duration::from_secs(45);

struct Options {
    binaries: Vec<PathBuf>,
    only: Option<String>,
    dir: PathBuf,
    repeat: usize,
    markdown: bool,
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, DynError> {
    let mut options = Options {
        binaries: Vec::new(),
        only: None,
        dir: workspace().join("target/bench-editor"),
        repeat: 5,
        markdown: false,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--vx" => options.binaries.push(fs::canonicalize(value()?)?),
            "--only" => options.only = Some(value()?),
            "--dir" => options.dir = std::path::absolute(value()?)?,
            "--repeat" => options.repeat = value()?.parse::<usize>()?.max(1),
            "--markdown" => options.markdown = true,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    if options.binaries.is_empty() {
        let status = Command::new(std::env::var("CARGO").unwrap_or("cargo".into()))
            .args(["build", "--release", "-p", "vortex-term"])
            .current_dir(workspace())
            .status()?;
        if !status.success() {
            return Err("the release build failed".into());
        }
        options.binaries.push(workspace().join("target/release/vx"));
    }
    Ok(options)
}

/// The grammars the cases need, built once from the sources of `runtime/grammars`.
fn grammars(options: &Options) -> Result<PathBuf, DynError> {
    let home = options.dir.join("grammar-build");
    let runtime = home.join("vortex/runtime");
    let marker = home.join("complete");
    if !marker.exists() {
        eprintln!("building grammars");
        fs::create_dir_all(runtime.join("grammars"))?;
        let sources = runtime.join("grammars/sources");
        if !sources.exists() {
            std::os::unix::fs::symlink(workspace().join("runtime/grammars/sources"), sources)?;
        }
        fs::write(
            home.join("vortex/languages.toml"),
            "use-grammars = { only = [\"rust\", \"json\"] }\n",
        )?;
        let status = Command::new(&options.binaries[0])
            .args(["--grammar", "build"])
            .env("XDG_CONFIG_HOME", &home)
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env_remove("CARGO_MANIFEST_DIR")
            .env_remove("VORTEX_RUNTIME")
            .status()?;
        if !status.success() || !runtime.join("grammars/rust.so").exists() {
            return Err("building the grammars failed".into());
        }
        fs::write(marker, "")?;
    }
    Ok(runtime.join("grammars"))
}

/// A run of `vx`: its own home, configuration and working folder.
struct Run {
    home: PathBuf,
    work: PathBuf,
}

struct Setup<'a> {
    data: cases::Data,
    config: &'a str,
    server: Option<&'a str>,
    copies: &'a [&'a str],
    dashboard: bool,
}

impl Setup<'_> {
    fn prepare(&self, options: &Options) -> Result<Run, DynError> {
        let data = generate::data(&options.dir, self.data.0, self.data.1)?;
        let home = options.dir.join("run/home");
        let _ = fs::remove_dir_all(options.dir.join("run"));
        let config = home.join("config/vortex");
        fs::create_dir_all(config.join("runtime/grammars"))?;
        for grammar in fs::read_dir(grammars(options)?)? {
            let grammar = grammar?;
            if grammar.path().extension().is_some_and(|e| e == "so") {
                let to = config.join("runtime/grammars").join(grammar.file_name());
                std::os::unix::fs::symlink(grammar.path(), to)?;
            }
        }
        let editor = if self.dashboard {
            ""
        } else {
            "dashboard = false\n"
        };
        fs::write(
            config.join("config.toml"),
            format!(
                "[editor]\ndashboard-background = \"off\"\n{editor}\
                 [editor.animations]\nscroll = false\n{}",
                self.config
            ),
        )?;
        let languages = match self.server {
            Some(mode) => format!(
                "[language-server.bench]\ncommand = {:?}\nargs = [\"bench-editor-lsp\", {mode:?}]\n\
                 [[language]]\nname = \"rust\"\nlanguage-servers = [\"bench\"]\n",
                std::env::current_exe()?.display().to_string()
            ),
            // no server of the machine's takes part
            None => "[[language]]\nname = \"rust\"\nlanguage-servers = []\n\
                     [[language]]\nname = \"json\"\nlanguage-servers = []\n"
                .into(),
        };
        fs::write(config.join("languages.toml"), languages)?;
        let work = if self.copies.is_empty() {
            data
        } else {
            let work = options.dir.join("run/work");
            fs::create_dir_all(&work)?;
            for file in self.copies {
                fs::copy(data.join(file), work.join(file))?;
            }
            work
        };
        Ok(Run { home, work })
    }
}

impl Run {
    fn start(&self, binary: &Path, args: &[String]) -> Result<Vx, DynError> {
        let runtime = workspace().join("runtime");
        let [config, cache, data, state] =
            ["config", "cache", "data", "state"].map(|name| self.home.join(name));
        Vx::start(
            binary,
            args,
            &self.work,
            &[
                ("HOME", &self.home),
                ("XDG_CONFIG_HOME", &config),
                ("XDG_CACHE_HOME", &cache),
                ("XDG_DATA_HOME", &data),
                ("XDG_STATE_HOME", &state),
                ("VORTEX_RUNTIME", &runtime),
            ],
        )
    }
}

/// The bytes a terminal sends for `keys`, one string of them for each key.
fn encode(keys: &str) -> Vec<Vec<u8>> {
    let mut encoded = Vec::new();
    let mut rest = keys;
    while let Some(c) = rest.chars().next() {
        let named = rest.strip_prefix('<').and_then(|tail| {
            let (name, tail) = tail.split_once('>')?;
            let bytes: Vec<u8> = match name {
                "space" => b" ".to_vec(),
                "ret" => b"\r".to_vec(),
                "esc" => b"\x1b".to_vec(),
                "tab" => b"\t".to_vec(),
                "pagedown" => b"\x1b[6~".to_vec(),
                _ => match name.split_once('-')? {
                    ("C", key) => vec![key.bytes().next()? & 0x1f],
                    ("A", key) => format!("\x1b{key}").into_bytes(),
                    _ => return None,
                },
            };
            Some((bytes, tail))
        });
        match named {
            Some((bytes, tail)) => {
                encoded.push(bytes);
                rest = tail;
            }
            None => {
                encoded.push(c.to_string().into_bytes());
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    encoded
}

/// Presses the keys of `step`, measuring the last.
fn press(vx: &mut Vx, step: &Step) -> Result<Measure, DynError> {
    let mut keys = encode(&step.keys);
    let last = keys.pop().ok_or("a step without keys")?;
    if keys.len() > 4 {
        vx.write(&keys.concat())?;
        vx.wait_quiet(Duration::from_millis(200));
    } else {
        for key in keys {
            vx.write(&key)?;
            vx.wait_quiet(Duration::from_millis(300));
        }
    }
    let measure = vx.measure(
        &last,
        &Wait {
            text: step.until,
            settle: step.settle,
            exit: step.exit,
        },
    )?;
    if !step.exit {
        vx.wait_quiet(step.settle);
    }
    Ok(measure)
}

fn median(mut values: Vec<Duration>) -> Option<Duration> {
    values.sort();
    // the middle one, or halfway between the two middle ones
    let upper = *values.get(values.len() / 2)?;
    Some((values[(values.len() - 1) / 2] + upper) / 2)
}

/// The samples of one step of one binary.
#[derive(Default)]
struct Samples {
    measures: Vec<Measure>,
    /// Why there are none, or what was not as awaited.
    note: Option<&'static str>,
}

impl Samples {
    fn median(&self, field: fn(&Measure) -> Option<Duration>) -> Option<Duration> {
        median(self.measures.iter().filter_map(field).collect())
    }
}

fn run_case(
    options: &Options,
    case: &Case,
    binary: &Path,
    column: usize,
    screens: Option<&mut String>,
    samples: &mut [Samples],
) -> Result<(), DynError> {
    let setup = Setup {
        data: case.data,
        config: case.config,
        server: case.server,
        copies: case.copies,
        dashboard: false,
    };
    let run = setup.prepare(options)?;
    let mut vx = run.start(binary, &case.args)?;
    let started = vx.measure_start(&Wait {
        text: (!case.ready.is_empty()).then_some(case.ready),
        settle: Duration::from_millis(1000),
        exit: false,
    });
    if started.done.is_none_or(|done| done >= pty::LIMIT) {
        eprintln!(
            "{} [{column}]: never ready. The screen:\n{}",
            case.name,
            vx.screen()
        );
    }
    let mut screens = screens;
    for (step, samples) in case.steps.iter().zip(samples) {
        for _ in 0..step.times {
            if vx.exited() {
                samples.note = Some("vx had ended");
                break;
            }
            samples.measures.push(press(&mut vx, step)?);
            if step.expect.is_some_and(|text| !vx.screen().contains(text)) {
                samples.note = Some(UNEXPECTED);
            }
        }
        if let Some(screens) = screens.as_deref_mut() {
            writeln!(
                screens,
                "=== {} ({:?})\n{}",
                step.label,
                step.keys,
                vx.screen()
            )?;
        }
    }
    Ok(())
}

fn time(duration: Option<Duration>) -> String {
    match duration {
        None => "-".into(),
        Some(time) if time >= pty::LIMIT => ">30 s".into(),
        Some(time) => {
            let ms = time.as_secs_f64() * 1000.0;
            if ms >= 1000.0 {
                format!("{:.2} s", ms / 1000.0)
            } else if ms >= 100.0 {
                format!("{ms:.0} ms")
            } else {
                format!("{ms:.1} ms")
            }
        }
    }
}

struct Table {
    markdown: bool,
}

impl Table {
    fn row(&self, cells: &[String]) {
        if self.markdown {
            println!("| {} |", cells.join(" | "));
        } else {
            let line: Vec<String> = cells
                .iter()
                .enumerate()
                .map(|(n, cell)| match n {
                    0 => format!("{cell:<22}"),
                    1 => format!("{cell:<34}"),
                    _ => format!("{cell:>12}"),
                })
                .collect();
            println!("{}", line.join(" "));
        }
    }

    fn header(&self, title: &str, first: [&str; 2], columns: &[&str], binaries: usize) {
        println!("\n## {title}\n");
        let mut cells: Vec<String> = first.map(String::from).to_vec();
        for n in 1..=binaries {
            cells.extend(columns.iter().map(|column| match binaries {
                1 => column.to_string(),
                _ => format!("{column} [{n}]"),
            }));
        }
        self.row(&cells);
        if self.markdown {
            println!("|{}", "---|".repeat(cells.len()));
        }
    }
}

fn steps(options: &Options, table: &Table) -> Result<(), DynError> {
    let cases = cases::cases();
    let mut headed = false;
    for case in cases
        .iter()
        .filter(|case| selected(options, case.group, case.name))
    {
        let binaries = options.binaries.len();
        let mut samples: Vec<Vec<Samples>> = (0..binaries)
            .map(|_| case.steps.iter().map(|_| Samples::default()).collect())
            .collect();
        let mut spent = vec![Duration::ZERO; binaries];
        for repeat in 0..options.repeat {
            for (column, binary) in options.binaries.iter().enumerate() {
                if repeat >= MIN_REPEATS && spent[column] > BUDGET {
                    continue;
                }
                eprintln!("{} [{}], run {}", case.name, column + 1, repeat + 1);
                let start = Instant::now();
                let mut screens = String::new();
                run_case(
                    options,
                    case,
                    binary,
                    column + 1,
                    (repeat == 0).then_some(&mut screens),
                    &mut samples[column],
                )?;
                spent[column] += start.elapsed();
                if repeat == 0 {
                    let dir = options.dir.join("screens");
                    fs::create_dir_all(&dir)?;
                    let name = case.name.replace([' ', '/'], "-");
                    fs::write(dir.join(format!("{name}.{}.txt", column + 1)), screens)?;
                }
            }
        }
        if !headed {
            table.header(
                "Keys",
                ["case", "step"],
                &["frame", "held", "done"],
                binaries,
            );
            headed = true;
        }
        for (n, step) in case.steps.iter().enumerate() {
            let mut cells = vec![case.name.to_string(), step.label.clone()];
            let mut flagged = false;
            for samples in &samples {
                let samples = &samples[n];
                let frame = samples.median(|m| m.frame);
                let held = samples.median(|m| m.held);
                flagged |= [frame, held].iter().flatten().any(|time| *time > SLOW);
                cells.push(time(frame));
                cells.push(time(held));
                cells.push(match samples.note {
                    Some(note) if samples.measures.is_empty() => note.into(),
                    _ => time(samples.median(|m| m.done)),
                });
            }
            if flagged {
                cells[1].push_str(" !");
            }
            if samples.iter().any(|s| s[n].note == Some(UNEXPECTED)) {
                cells[1].push_str(" ?");
            }
            table.row(&cells);
        }
    }
    Ok(())
}

/// Whether `--only` selects what has this group and name: the name of a group selects that
/// group, anything else the names that hold it.
fn selected(options: &Options, group: &str, name: &str) -> bool {
    let Some(only) = &options.only else {
        return true;
    };
    let is_group = ["startup", "memory"].contains(&only.as_str())
        || cases::cases().iter().any(|case| case.group == only);
    if is_group {
        group == only
    } else {
        name.contains(only.as_str())
    }
}

/// The groups and what is in each.
fn list() {
    for case in cases::cases() {
        println!("{:<22} {}", case.group, case.name);
    }
    for what in sections::STARTS {
        println!("{:<22} startup: {}", "startup", what.0);
    }
    for feature in cases::features() {
        println!("{:<22} memory: {}", "memory", feature.name);
    }
}

pub fn run(args: impl Iterator<Item = String>) -> Result<(), DynError> {
    let args: Vec<String> = args.collect();
    if args.iter().any(|arg| arg == "--list") {
        list();
        return Ok(());
    }
    let options = options(args.into_iter())?;
    fs::create_dir_all(&options.dir)?;
    let table = Table {
        markdown: options.markdown,
    };
    for (n, binary) in options.binaries.iter().enumerate() {
        println!("[{}] {}", n + 1, binary.display());
    }
    steps(&options, &table)?;
    sections::startup(&options, &table)?;
    sections::memory(&options, &table)
}
