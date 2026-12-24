//! Codex's animations: the minimap's and the Atlas's camera gliding instead of snapping, on a clock
//! the test sets (`animate::set_clock`): the test draws each frame (`app.render()`) at the time it
//! sets, so no test sleeps and no frame is missed.
//!
//! - frames: a glide lasts its duration however many frames are drawn, and a slow frame drops
//!   frames instead of stretching it; nothing is asked for at rest or with the toggles off;
//! - retargeting: keys mid-glide move the cursor at once and the camera on from where it is,
//!   with nothing queued;
//! - `:set` turns them on and off at once;
//! - the minimap's cross-fade between structure and relations;
//! - forms held through a glide, and a new map mid-glide.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vortex_codex_layout::{Camera, Form, NodeId};
use vortex_term::codex::{animate, session, Codex};

use super::codex::{codex, place};
use super::git_log::{screen_rows, Session};
use super::helpers::{test_config, AppBuilder};

/// The thread's clock, set by the test; back to the system's when dropped.
struct Clock(Instant);

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        animate::set_clock(Some(now));
        Self(now)
    }

    fn advance(&mut self, by: Duration) {
        self.0 += by;
        animate::set_clock(Some(self.0));
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        animate::set_clock(None);
    }
}

/// A repository of four folders of a few files each (one with a folder in it), and a file at
/// the top.
fn repo() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let body = |lines: usize| -> String {
        (0..lines)
            .map(|i| format!("pub fn f{i}() {{\n    let x = {i};\n}}\n\n"))
            .collect()
    };
    for (folder, files, lines) in [
        ("alpha", 6, 40),
        ("beta", 5, 30),
        ("gamma", 4, 20),
        ("delta", 3, 10),
    ] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        for file in 0..files {
            std::fs::write(
                root.join(folder).join(format!("f{file}.rs")),
                body(lines - file),
            )
            .unwrap();
        }
    }
    std::fs::create_dir_all(root.join("delta/deep")).unwrap();
    std::fs::write(root.join("delta/deep/inner.rs"), body(5)).unwrap();
    std::fs::write(root.join("main.rs"), body(3)).unwrap();
    (dir, root)
}

/// A session with the animations given on (the tests' default is both off).
fn session_with(root: &Path, minimap: bool, atlas: bool) -> Session {
    let mut config = test_config();
    config.editor.codex.animations.minimap = minimap.into();
    config.editor.codex.animations.atlas = atlas.into();
    let app = AppBuilder::new()
        .with_config(config)
        .with_file(root.join("main.rs"), None)
        .build()
        .unwrap();
    // the default theme (the log's test theme has too few scopes for Codex)
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    }
}

/// Opens Codex at the repository's root, in the Index, the cursor on its first item.
async fn open_root(root: &Path, minimap: bool, atlas: bool) -> Session {
    let mut session = session_with(root, minimap, atlas);
    session
        .keys(&format!(":codex {}<ret>", root.display()))
        .await;
    session.wait_for_place("", "alpha").await;
    session
}

fn screen(session: &Session) -> &Codex {
    codex(session).expect("Codex is open")
}

/// Draws a frame at the clock's time.
async fn frame(session: &mut Session) {
    session.app.render().await;
}

/// Draws frames every 10 ms until nothing moves (at most 2 s of the clock).
async fn settle(session: &mut Session, clock: &mut Clock) {
    for _ in 0..200 {
        if !screen(session).animating() {
            return;
        }
        clock.advance(Duration::from_millis(10));
        frame(session).await;
    }
    panic!("still moving after 2 s");
}

/// The Atlas's camera at rest: the one the keys work on.
fn rest(session: &Session) -> Camera {
    screen(session).atlas_rest().expect("the Atlas is drawn")
}

/// The minimap's room on the screen, row by row, trailing blanks cut (Codex is the only
/// window, at the top left).
fn room(session: &Session) -> Vec<String> {
    let room = screen(session)
        .index()
        .and_then(|index| index.minimap)
        .expect("room for the minimap");
    screen_rows(&session.app)
        .iter()
        .skip(1 + room.y as usize)
        .take(room.h as usize)
        .map(|row| {
            let row: String = row
                .chars()
                .skip(room.x as usize)
                .take(room.w as usize)
                .collect();
            row.trim_end().to_string()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_glide_lasts_its_duration_however_many_frames_are_drawn() {
    let (_dir, root) = repo();
    let mut clock = Clock::new();
    let mut session = open_root(&root, false, true).await;
    // the Atlas opens from the minimap's view, and glides to its own
    let minimap = screen(&session)
        .minimap_camera()
        .expect("the minimap's structure");
    session.keys("e").await;
    assert_eq!(screen(&session).atlas_camera(), Some(minimap));
    assert!(screen(&session).animating());
    settle(&mut session, &mut clock).await;
    let start = rest(&session);
    assert_ne!(start, minimap);
    assert_eq!(screen(&session).atlas_camera(), Some(start));

    // many frames: at the key the camera is where it was; it rests exactly a duration later
    // (closer: the repository's view is as far out as it goes)
    session.keys("+").await;
    let target = rest(&session);
    assert!(target.scale < start.scale, "{target:?} {start:?}");
    assert_eq!(screen(&session).atlas_camera(), Some(start));
    assert!(
        screen(&session).frame_wake().is_some(),
        "a frame is asked for"
    );
    let mut at_200 = None;
    let mut last = start.scale;
    for step in 1..=25 {
        clock.advance(Duration::from_millis(10));
        frame(&mut session).await;
        let camera = screen(&session).atlas_camera().unwrap();
        if step < 25 {
            assert!(screen(&session).animating(), "moving at {step}0 ms");
            assert!(camera.scale < last, "zooming in at every frame: {step}");
        }
        if step == 20 {
            at_200 = Some(camera);
        }
        last = camera.scale;
    }
    assert!(
        !screen(&session).animating(),
        "at rest after {:?}",
        animate::ATLAS
    );
    assert_eq!(screen(&session).atlas_camera(), Some(target));
    assert!(
        screen(&session).frame_wake().is_none(),
        "nothing asked for at rest"
    );

    // back, then the same glide drawn with one slow frame: the camera of the moment, not the
    // next one in line
    session.keys("-").await;
    settle(&mut session, &mut clock).await;
    assert_eq!(rest(&session), start);
    session.keys("+").await;
    clock.advance(Duration::from_millis(200));
    frame(&mut session).await;
    assert_eq!(screen(&session).atlas_camera(), at_200);
    clock.advance(Duration::from_millis(50));
    frame(&mut session).await;
    assert!(!screen(&session).animating());
    assert_eq!(screen(&session).atlas_camera(), Some(target));

    // and with no frame at all in between: one frame a second later is at rest
    session.keys("-").await;
    clock.advance(Duration::from_secs(1));
    frame(&mut session).await;
    assert!(!screen(&session).animating());
    assert_eq!(screen(&session).atlas_camera(), Some(start));
}

#[tokio::test(flavor = "multi_thread")]
async fn off_snaps_and_set_turns_them_on_and_off_at_once() {
    let (_dir, root) = repo();
    let mut clock = Clock::new();
    let mut session = open_root(&root, false, false).await;
    // the minimap and the Atlas off: every key snaps, no frame is ever asked for
    for key in ["j", "k", "l", "h"] {
        session.keys(key).await;
        assert!(!screen(&session).animating(), "{key}");
        assert!(screen(&session).frame_wake().is_none(), "{key}");
    }
    session.keys("e").await;
    for key in ["-", "+", "<ret>", "<esc>"] {
        session.keys(key).await;
        assert!(!screen(&session).animating(), "{key}");
        assert!(screen(&session).frame_wake().is_none(), "{key}");
        assert_eq!(screen(&session).atlas_camera(), Some(rest(&session)));
    }
    // on at once
    session.keys(":set codex.animations.atlas true<ret>").await;
    session.keys("+").await;
    assert!(screen(&session).animating());
    settle(&mut session, &mut clock).await;
    // off again, mid-glide: the next frame is at rest
    session.keys("-").await;
    assert!(screen(&session).animating());
    session.keys(":set codex.animations.atlas false<ret>").await;
    frame(&mut session).await;
    assert!(!screen(&session).animating());
    assert!(screen(&session).frame_wake().is_none());
    assert_eq!(screen(&session).atlas_camera(), Some(rest(&session)));

    // the minimap likewise
    session.keys("e").await;
    session
        .keys(":set codex.animations.minimap true<ret>")
        .await;
    session.keys("h").await;
    settle(&mut session, &mut clock).await;
    session.keys("j").await;
    assert!(screen(&session).animating(), "the minimap glides");
}

/// The node the minimap's hovered item is in the map, and its place in the world.
fn hovered_point(editor: &vortex_view::Editor, codex: &Codex) -> vortex_codex_layout::Point {
    let (_, id) = codex.index().unwrap().hovered().unwrap();
    session::with(editor, |session| session.map.as_ref()?.layout.point(id))
        .flatten()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_mid_glide_move_the_cursor_at_once_and_retarget_without_a_queue() {
    let (_dir, root) = repo();
    let mut clock = Clock::new();
    let mut session = open_root(&root, true, false).await;
    settle(&mut session, &mut clock).await;
    let first = screen(&session).minimap_camera().unwrap();
    assert_eq!(
        first.center,
        hovered_point(&session.app.editor, screen(&session))
    );
    let folders = ["alpha", "beta", "gamma"];
    let mut drawn = first;
    for (i, folder) in folders.iter().enumerate().skip(1) {
        session.keys("j").await;
        // the cursor, the columns and the info line are there at once
        assert_eq!(place(&session).unwrap().1, *folder);
        let rows = screen_rows(&session.app);
        assert!(
            rows.last().is_some_and(|row| row.contains(folder))
                || rows.iter().rev().take(3).any(|row| row.contains(folder)),
            "the info line names {folder}: {rows:#?}"
        );
        // the camera goes on from where it was drawn: no jump
        assert_eq!(screen(&session).minimap_camera(), Some(drawn), "{i}");
        clock.advance(Duration::from_millis(50));
        frame(&mut session).await;
        drawn = screen(&session).minimap_camera().unwrap();
        assert!(screen(&session).animating());
    }
    // the last key's glide ends a duration after it, at the last target: nothing queued
    let last = hovered_point(&session.app.editor, screen(&session));
    clock.advance(animate::MINIMAP - Duration::from_millis(51));
    frame(&mut session).await;
    assert!(screen(&session).animating());
    clock.advance(Duration::from_millis(1));
    frame(&mut session).await;
    assert!(!screen(&session).animating());
    assert_eq!(screen(&session).minimap_camera().unwrap().center, last);
    assert!(screen(&session).frame_wake().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_minimap_cross_fades_between_structure_and_relations() {
    use vortex_codex_layout::minimap::Mode;
    let (_dir, root) = repo();
    let mut clock = Clock::new();
    let mut session = open_root(&root, true, false).await;
    settle(&mut session, &mut clock).await;
    let structure = room(&session);
    // into alpha: the cursor on a file, relations
    session.keys("l").await;
    let (from, progress) = screen(&session).minimap_fading().expect("a cross-fade");
    assert_eq!((from.mode, progress), (Mode::Structure, 0.0));
    assert_eq!(screen(&session).minimap().unwrap().mode, Mode::Relations);
    // at first the old picture, all of it
    assert_eq!(room(&session), structure);
    clock.advance(animate::FADE / 2);
    frame(&mut session).await;
    let middle = room(&session);
    assert_ne!(middle, structure, "halfway: the new picture shows");
    clock.advance(animate::FADE / 2);
    frame(&mut session).await;
    assert!(screen(&session).minimap_fading().is_none());
    assert!(!screen(&session).animating());
    let relations = room(&session);
    assert_ne!(middle, relations, "halfway: the old picture still shows");

    // the same picture as with no animation at all
    let mut snapping = open_root(&root, false, false).await;
    snapping.keys("l").await;
    snapping.run_for(Duration::from_millis(50)).await;
    assert_eq!(room(&snapping), relations);

    // and back to structure fades too; relations to relations doesn't (no camera, the node
    // stays in the middle)
    session.keys("j").await;
    assert!(screen(&session).minimap_fading().is_none(), "file to file");
    session.keys("h").await;
    let (from, _) = screen(&session)
        .minimap_fading()
        .expect("a cross-fade back");
    assert_eq!(from.mode, Mode::Relations);
}

/// The form of each card of the Atlas as painted.
fn forms(codex: &Codex) -> HashMap<NodeId, Form> {
    codex
        .atlas_painted()
        .unwrap()
        .placement
        .cards
        .iter()
        .map(|card| (card.id, card.form))
        .collect()
}

fn rank(form: Form) -> u8 {
    match form {
        Form::Box => 2,
        Form::Block => 1,
        Form::Blip => 0,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cards_keep_their_forms_through_a_glide() {
    let (_dir, root) = repo();
    let mut clock = Clock::new();
    let mut session = open_root(&root, false, true).await;
    session.keys("e").await;
    settle(&mut session, &mut clock).await;
    // in to the closest zoom and out again, and into a folder and out: each glide's frames
    for keys in ["+++", "---", "<ret>", "<esc>"] {
        session.keys(keys).await;
        let mut seen: HashMap<NodeId, u8> = HashMap::new();
        let mut frames = 0;
        while screen(&session).animating() {
            for (id, form) in forms(screen(&session)) {
                let rank = rank(form);
                if let Some(&before) = seen.get(&id) {
                    assert!(
                        rank <= before,
                        "{keys}: {id:?} grew from {before} to {rank}"
                    );
                }
                seen.insert(id, rank);
            }
            clock.advance(Duration::from_millis(10));
            frame(&mut session).await;
            frames += 1;
        }
        assert!(frames > 5, "{keys}: {frames} frames");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_map_mid_glide_moves_nothing() {
    let (_dir, root) = repo();
    let mut clock = Clock::new();
    let mut session = open_root(&root, false, true).await;
    session.keys("e").await;
    settle(&mut session, &mut clock).await;
    session.keys("-").await;
    clock.advance(Duration::from_millis(100));
    frame(&mut session).await;
    let before = screen(&session).atlas_camera().unwrap();
    let target = rest(&session);
    let points = |session: &Session| {
        session::with(&session.app.editor, |codex| {
            let map = codex.map.as_ref()?;
            Some(
                map.graph
                    .nodes()
                    .filter_map(|(id, _)| Some((map.graph.path(id), map.layout.point(id)?)))
                    .collect::<HashMap<_, _>>(),
            )
        })
        .flatten()
        .unwrap()
    };
    let old = points(&session);
    // a new map arrives, laid out again from the graph, as the background does
    session::with(&session.app.editor, |codex| {
        if let Some(map) = codex.map.as_mut() {
            map.layout = vortex_codex_layout::layout(&map.graph);
        }
        codex.version += 1;
    });
    frame(&mut session).await;
    // the same moment: the same camera, the same target, every node where it was
    assert_eq!(screen(&session).atlas_camera(), Some(before));
    assert_eq!(rest(&session), target);
    assert_eq!(points(&session), old);
    // and it goes on to rest on time
    clock.advance(animate::ATLAS - Duration::from_millis(100));
    frame(&mut session).await;
    assert!(!screen(&session).animating());
    assert_eq!(screen(&session).atlas_camera(), Some(target));
}
