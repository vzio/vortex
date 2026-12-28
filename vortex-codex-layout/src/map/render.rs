//! A view of the whole repository drawn into character cells: tree lines and cards.
//!
//! This is the Atlas, the skim of the repository, and the map of the Archive. It shows **belonging only**: which
//! folder holds which file, which file which function. It draws no import and no call lines, no
//! arrow tip, no count: connections belong to the Folio, and a skim stays calm
//! without them.
//!
//! - **Characters**: ASCII and the box-drawing and block characters the fork already draws.
//!   Boxes are light (`┌─┐`; a folder's corners rounded `╭╮`), the focus's heavy (`┏━┓`); a
//!   block is `■` and its line (`■ name - 124 loc`); a blip is `■`.
//! - **Tree lines** (optional, on by default): faint dashed lines (`╌` `╎` `╱` `╲`) from a node
//!   to each of its children drawn, under everything else, so a folder reads as the centre of
//!   what it holds.
//! - **Groups**: each cell says the group (top folder) of what it draws, for the tints; a tree
//!   line has its child's.

use crate::graph::{Graph, Kind, NodeId};
use crate::map::cards::{place, place_holding, Form, Held, Placement, Public, Scene, World, BLIP};
use crate::map::layout::Layout;
use crate::map::zoom::Camera;
use crate::rect::Rect;
use crate::text::title;

/// What a cell is, for its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Class {
    #[default]
    Blank,
    /// A card's border.
    Border,
    /// The focus's border.
    FocusBorder,
    /// A card's name.
    Title,
    /// The focus's name (in its box, or its block).
    FocusTitle,
    /// A card's other lines, and a block's after its name.
    Text,
    /// A block's mark and name.
    Block,
    Blip,
    /// A tree line.
    Tree,
    /// The name or square of a card that is on the Folio.
    Folio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub class: Class,
    /// The group (top folder) of what the cell draws, for tints; 0 for none.
    pub group: u16,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            class: Class::Blank,
            group: 0,
        }
    }
}

/// A grid of cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::default(); width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.width + x]
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| y as usize * self.width + x as usize)
    }

    fn put(&mut self, x: i32, y: i32, cell: Cell) {
        if let Some(index) = self.at(x, y) {
            self.cells[index] = cell;
        }
    }

    /// The characters, one line per row, trailing spaces trimmed.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for row in self.cells.chunks(self.width.max(1)) {
            let line: String = row.iter().map(|cell| cell.ch).collect();
            text.push_str(line.trim_end());
            text.push('\n');
        }
        text
    }
}

/// What to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub focus: NodeId,
    pub camera: Camera,
    pub width: usize,
    pub height: usize,
    /// Faint lines from each node to its children.
    pub tree_lines: bool,
}

impl View {
    /// The view of `focus`'s system: the whole repository, `focus`'s disk fitted to a canvas of
    /// `width` by `height`.
    pub fn fit(layout: &Layout, focus: NodeId, width: usize, height: usize) -> Self {
        Self {
            focus,
            camera: Camera::fit(layout, focus, width, height),
            width,
            height,
            tree_lines: true,
        }
    }
}

/// A drawn view.
#[derive(Debug, Clone)]
pub struct Drawing {
    pub canvas: Canvas,
    /// Every card placed, also those just off the canvas (for the cursor to reach).
    pub placement: Placement,
}

impl Drawing {
    /// The files whose cards would name their public functions, which `public` doesn't have.
    pub fn unread(&self, graph: &Graph, public: &Public) -> Vec<NodeId> {
        let cards = self.placement.cards.iter();
        let boxes = cards
            .filter(|card| card.form == Form::Box)
            .map(|card| card.id);
        boxes
            .filter(|id| !public.files.contains_key(id))
            .filter(|&id| graph.node(id).kind == Kind::File && !graph.node(id).children.is_empty())
            .collect()
    }
}

/// Draws `view` of `world`; a frame of an animation when `held` is given: the cards keep the forms
/// held ([`Held`]).
pub fn render(world: &World, view: &View, held: Option<&mut Held>) -> Drawing {
    let scene = Scene {
        world: *world,
        camera: view.camera,
        width: view.width.max(1),
        height: view.height.max(1),
        focus: view.focus,
    };
    let placement = match held {
        Some(held) => place_holding(&scene, held),
        None => place(&scene),
    };
    paint(world.graph, world.layout, placement, view)
}

/// Marks the cards of the nodes on the Folio: their names and blocks in [`Class::Folio`].
pub fn mark_folio(drawing: &mut Drawing, on_folio: &[NodeId]) {
    for &id in on_folio {
        let Some(card) = drawing.placement.card(id) else {
            continue;
        };
        let rect = card.rect;
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                if let Some(index) = drawing.canvas.at(x, y) {
                    let cell = &mut drawing.canvas.cells[index];
                    if matches!(cell.class, Class::Title | Class::FocusTitle | Class::Block) {
                        cell.class = Class::Folio;
                    }
                }
            }
        }
    }
}

/// Paints a placement.
pub fn paint(graph: &Graph, layout: &Layout, placement: Placement, view: &View) -> Drawing {
    let (width, height) = (view.width.max(1), view.height.max(1));
    let mut canvas = Canvas::new(width, height);
    let screen = Rect::new(0, 0, width as i32, height as i32);
    // the cells cards take
    let mut taken = vec![false; width * height];
    for card in &placement.cards {
        let rect = card.rect;
        for y in rect.y.max(0)..rect.bottom().min(height as i32) {
            for x in rect.x.max(0)..rect.right().min(width as i32) {
                taken[y as usize * width + x as usize] = true;
            }
        }
    }

    // tree lines, under everything
    if view.tree_lines {
        for card in &placement.cards {
            let Some(parent) = graph.node(card.id).parent else {
                continue;
            };
            let Some(from) = placement.card(parent) else {
                continue;
            };
            let group = layout.group(card.id);
            for (x, y, ch) in line_cells(from.rect.center(), card.rect.center()) {
                let Some(index) = canvas.at(x, y) else {
                    continue;
                };
                if taken[index] || canvas.cells[index].class != Class::Blank {
                    continue;
                }
                let class = Class::Tree;
                canvas.put(x, y, Cell { ch, class, group });
            }
        }
    }

    // cards
    for card in &placement.cards {
        if !card.rect.intersects(&screen) {
            continue;
        }
        let node = graph.node(card.id);
        let focus = card.id == view.focus;
        let cell = |ch: char, class: Class| Cell {
            ch,
            class,
            group: layout.group(card.id),
        };
        let rect = card.rect;
        match card.form {
            Form::Blip => canvas.put(rect.x, rect.y, cell(BLIP, Class::Blip)),
            Form::Block => {
                // the mark and the name in the node's color, the rest as text
                let named = title(graph, card.id).chars().count() + 2;
                let class = if focus {
                    Class::FocusTitle
                } else {
                    Class::Block
                };
                for (offset, ch) in card.lines[0].chars().enumerate() {
                    let class = if offset < named { class } else { Class::Text };
                    canvas.put(rect.x + offset as i32, rect.y, cell(ch, class));
                }
            }
            Form::Box => {
                let (border, title) = if focus {
                    (Class::FocusBorder, Class::FocusTitle)
                } else {
                    (Class::Border, Class::Title)
                };
                let [h, v, tl, tr, bl, br] = if focus {
                    ['━', '┃', '┏', '┓', '┗', '┛']
                } else if matches!(node.kind, Kind::Folder | Kind::Repo | Kind::Dependency) {
                    ['─', '│', '╭', '╮', '╰', '╯']
                } else {
                    ['─', '│', '┌', '┐', '└', '┘']
                };
                for y in rect.y..rect.bottom() {
                    for x in rect.x..rect.right() {
                        let top = y == rect.y;
                        let bottom = y == rect.bottom() - 1;
                        let left = x == rect.x;
                        let right = x == rect.right() - 1;
                        let ch = match (top, bottom, left, right) {
                            (true, _, true, _) => tl,
                            (true, _, _, true) => tr,
                            (_, true, true, _) => bl,
                            (_, true, _, true) => br,
                            (true, _, _, _) | (_, true, _, _) => h,
                            (_, _, true, _) | (_, _, _, true) => v,
                            _ => ' ',
                        };
                        let class = if ch == ' ' { Class::Text } else { border };
                        canvas.put(x, y, cell(ch, class));
                    }
                }
                for (row, line) in card.lines.iter().enumerate() {
                    let class = if row == 0 { title } else { Class::Text };
                    for (offset, ch) in line.chars().enumerate() {
                        canvas.put(
                            rect.x + 2 + offset as i32,
                            rect.y + 1 + row as i32,
                            cell(ch, class),
                        );
                    }
                }
            }
        }
    }

    Drawing { canvas, placement }
}

/// The cells of a tree line from `a` to `b` (Bresenham), with the glyph of each step.
pub(crate) fn line_cells(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32, char)> {
    let (dx, dy) = ((b.0 - a.0).abs(), -(b.1 - a.1).abs());
    let (sx, sy) = (
        if a.0 < b.0 { 1 } else { -1 },
        if a.1 < b.1 { 1 } else { -1 },
    );
    let mut err = dx + dy;
    let (mut x, mut y) = a;
    let mut out = Vec::new();
    loop {
        if (x, y) == b {
            break;
        }
        let e2 = 2 * err;
        let (mut step_x, mut step_y) = (0, 0);
        if e2 >= dy {
            err += dy;
            x += sx;
            step_x = sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
            step_y = sy;
        }
        let ch = match (step_x, step_y) {
            (_, 0) => '╌',
            (0, _) => '╎',
            (sx, sy) if sx == sy => '╲',
            _ => '╱',
        };
        out.push((x, y, ch));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::Facts;
    use crate::graph::EdgeKind;
    use crate::map::layout::layout;
    use crate::map::zoom::Weights;

    fn render(graph: &Graph, layout: &Layout, facts: &Facts, view: &View) -> Drawing {
        let world = World {
            graph,
            layout,
            facts,
            weights: &Weights::by_links(graph).refocused(graph, view.focus),
            public: &Public::default(),
        };
        super::render(&world, view, None)
    }

    #[test]
    fn a_tree_line_is_dashed_and_diagonal_where_it_slants() {
        let cells = line_cells((0, 0), (6, 3));
        assert_eq!(cells.last().map(|c| (c.0, c.1)), Some((6, 3)));
        assert!(cells.iter().any(|c| c.2 == '╲'));
        assert!(line_cells((0, 0), (5, 0)).iter().all(|c| c.2 == '╌'));
        assert!(line_cells((0, 0), (0, 4)).iter().all(|c| c.2 == '╎'));
    }

    fn graph() -> Graph {
        let mut graph = Graph::new("demo");
        let main = graph.file("src/main.rs", 120);
        let lib = graph.file("src/lib.rs", 900);
        let view = graph.file("src/ui/view.rs", 400);
        graph.file("README.md", 0);
        graph.edge(main, lib, EdgeKind::Imports, 3, false);
        graph.edge(view, lib, EdgeKind::Imports, 1, false);
        graph.edge(lib, view, EdgeKind::Imports, 2, false);
        graph
    }

    #[test]
    fn a_node_the_layout_never_placed_is_skipped_until_it_is() {
        // a dependency an answer revealed after the layout was made (the crash of `V`: calls
        // into `std` while the focused file's functions were asked)
        let mut graph = graph();
        let world = layout(&graph);
        let lib = graph.find("src/lib.rs").unwrap();
        let serde = graph.dependency("serde");
        graph.edge(lib, serde, EdgeKind::Imports, 1, false);
        assert!(!world.contains(serde));
        let facts = Facts::new(&graph);
        let view = View::fit(&world, serde, 100, 30);
        let drawing = render(&graph, &world, &facts, &view);
        assert!(drawing.placement.card(serde).is_none());
        assert!(drawing.placement.card(lib).is_some());
        // the next layout places it
        let world = layout(&graph);
        let view = View::fit(&world, serde, 100, 30);
        let drawing = render(&graph, &world, &facts, &view);
        assert!(world.contains(serde));
        assert!(
            drawing.placement.card(serde).is_some(),
            "{}",
            drawing.canvas.to_text()
        );
    }

    #[test]
    fn the_cards_on_the_folio_are_marked() {
        let graph = graph();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let lib = graph.find("src/lib.rs").unwrap();
        let view = View::fit(&world, Graph::ROOT, 120, 40);
        let plain = render(&graph, &world, &facts, &view);
        let mut drawing = plain.clone();
        mark_folio(&mut drawing, &[lib]);
        let rect = drawing.placement.card(lib).unwrap().rect;
        let mut marked = 0;
        for (index, cell) in drawing.canvas.cells.iter().enumerate() {
            let (x, y) = (index % drawing.canvas.width, index / drawing.canvas.width);
            if cell.class == Class::Folio {
                marked += 1;
                assert!(rect.contains(x as i32, y as i32));
                assert_eq!(cell.ch, plain.canvas.cells[index].ch);
            } else {
                assert_eq!(*cell, plain.canvas.cells[index]);
            }
        }
        assert!(marked > 0, "{}", drawing.canvas.to_text());
    }

    #[test]
    fn the_same_view_draws_the_same_cells() {
        let graph = graph();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let view = View::fit(&world, Graph::ROOT, 100, 30);
        let a = render(&graph, &world, &facts, &view);
        let b = render(&graph, &world, &facts, &view);
        assert_eq!(a.canvas, b.canvas);
    }

    #[test]
    fn a_block_reads_mark_name_dash_what_it_is() {
        let mut graph = Graph::new("demo");
        graph.file("src/main.rs", 120);
        graph.file("src/lib.rs", 900);
        graph.file("src/ui/view.rs", 400);
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        // far enough out that the files are blocks, not boxes
        let mut found = false;
        'sizes: for w in (30..=200).step_by(5) {
            let view = View::fit(&world, Graph::ROOT, w, w / 3);
            let drawing = render(&graph, &world, &facts, &view);
            let text = drawing.canvas.to_text();
            let Some(card) = drawing.placement.cards.iter().find(|card| {
                card.form == Form::Block
                    && card.lines[0] == "■ lib.rs - 900 loc"
                    && card.rect.right() <= w as i32
            }) else {
                continue;
            };
            assert!(text.contains("■ lib.rs - 900 loc"), "{text}");
            let cell = drawing
                .canvas
                .get(card.rect.x as usize, card.rect.y as usize);
            assert_eq!((cell.ch, cell.class), ('■', Class::Block), "{text}");
            found = true;
            break 'sizes;
        }
        assert!(found, "no size drew lib.rs as a block");
    }

    #[test]
    fn imports_and_calls_draw_no_line() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 300);
        graph.file("src/b.rs", 300);
        let c = graph.file("lib/c.rs", 300);
        let f = graph.symbol(a, Kind::Member, "f", 20);
        let g = graph.symbol(c, Kind::Member, "g", 20);
        graph.set_callable(f, true);
        graph.set_callable(g, true);
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let view = View::fit(&world, Graph::ROOT, 120, 40);
        let bare = render(&graph, &world, &facts, &view);
        // the same cards painted for the graph with its edges
        graph.edge(a, c, EdgeKind::Imports, 5, false);
        graph.edge(f, g, EdgeKind::Calls, 5, false);
        let linked = paint(&graph, &world, bare.placement.clone(), &view);
        assert_eq!(bare.canvas, linked.canvas);
        // no heavy or double line, junction or arrow (the focus's border is heavy)
        for cell in &linked.canvas.cells {
            let heavy = "━┃═║┿╂→←↑↓".contains(cell.ch);
            assert!(!heavy || cell.class == Class::FocusBorder, "{}", cell.ch);
        }
    }

    #[test]
    fn cells_carry_their_top_folder() {
        let mut graph = Graph::new("demo");
        let a = graph.file("alpha/a.rs", 900);
        let b = graph.file("beta/b.rs", 900);
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let view = View::fit(&world, Graph::ROOT, 160, 60);
        let drawing = render(&graph, &world, &facts, &view);
        let group_of = |id: NodeId| {
            let card = drawing.placement.card(id).expect("card");
            drawing
                .canvas
                .get(card.rect.x as usize, card.rect.y as usize)
                .group
        };
        let (ga, gb) = (group_of(a), group_of(b));
        assert!(ga != 0 && gb != 0 && ga != gb, "{ga} {gb}");
        // a tree line has its child's group
        let lines: Vec<u16> = drawing
            .canvas
            .cells
            .iter()
            .filter(|cell| cell.class == Class::Tree)
            .map(|cell| cell.group)
            .collect();
        assert!(!lines.is_empty());
        assert!(lines.contains(&ga) && lines.contains(&gb), "{lines:?}");
    }
}
