//! Laying out a Folio: columns by the direction of the relations, rows by weight, and the graph
//! algorithms (components, topological order) under it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use super::{Folio, Item, Slot};

impl Folio {
    /// The links as item indices, directed ones only.
    fn edges(&self) -> Vec<(usize, usize)> {
        let index: HashMap<&str, usize> = self
            .items
            .iter()
            .enumerate()
            .map(|(at, item)| (item.path.as_str(), at))
            .collect();
        let mut edges: Vec<(usize, usize)> = self
            .links
            .iter()
            .filter(|link| link.kind.directed())
            .map(|link| (index[link.from.as_str()], index[link.to.as_str()]))
            .filter(|(from, to)| from != to)
            .collect();
        edges.sort_unstable();
        edges.dedup();
        edges
    }

    /// Lays out what needs it: new items get a slot (right of what they use, left of what uses
    /// them, near their neighbours' rows; with no relation, in the column with the fewest
    /// cards), then any item a relation says must be further right moves there, the fewest
    /// columns (relations within a cycle don't count). Nothing else moves. Returns whether
    /// a slot changed.
    pub fn arrange(&mut self) -> bool {
        let before: Vec<Option<Slot>> = self.items.iter().map(|item| item.slot).collect();
        let edges = self.edges();
        let n = self.items.len();
        let neighbours = |at: usize| -> Vec<usize> {
            let mut out: Vec<usize> = edges
                .iter()
                .filter_map(|&(from, to)| {
                    (from == at)
                        .then_some(to)
                        .or_else(|| (to == at).then_some(from))
                })
                .collect();
            // an undirected relation (changes with) pulls to the same rows
            for link in self.links.iter().filter(|link| !link.kind.directed()) {
                let (Some(from), Some(to)) = (self.position(&link.from), self.position(&link.to))
                else {
                    continue;
                };
                if from == at {
                    out.push(to);
                } else if to == at {
                    out.push(from);
                }
            }
            out
        };
        let neighbours: Vec<Vec<usize>> = (0..n).map(neighbours).collect();
        // columns first: right of what it uses, left of what uses it
        let mut fresh = Vec::new();
        for at in 0..n {
            if self.items[at].slot.is_some() {
                continue;
            }
            let column_of = |other: usize, items: &[Item]| items[other].slot.map(|s| s.column);
            let preds: Vec<i32> = edges
                .iter()
                .filter(|&&(_, to)| to == at)
                .filter_map(|&(from, _)| column_of(from, &self.items))
                .collect();
            let succs: Vec<i32> = edges
                .iter()
                .filter(|&&(from, _)| from == at)
                .filter_map(|&(_, to)| column_of(to, &self.items))
                .collect();
            let mut column = if let Some(&most) = preds.iter().max() {
                most + 1
            } else if let Some(&least) = succs.iter().min() {
                least - 1
            } else {
                self.emptiest_column()
            };
            if column < 0 {
                // everything moves right together: the page grows a column on the left
                for item in &mut self.items {
                    if let Some(slot) = &mut item.slot {
                        slot.column -= column;
                    }
                }
                column = 0;
            }
            self.items[at].slot = Some(Slot { column, row: UNSET });
            fresh.push(at);
        }
        // the relations' direction: a target right of its source (within a cycle, no rule)
        let component = components(n, &edges);
        for at in topological(n, &edges, &component) {
            let Some(slot) = self.items[at].slot else {
                continue;
            };
            let needed = edges
                .iter()
                .filter(|&&(from, to)| to == at && component[from] != component[at])
                .filter_map(|&(from, _)| self.items[from].slot.map(|s| s.column + 1))
                .max();
            if let Some(needed) = needed.filter(|&needed| needed > slot.column) {
                let row = match slot.row {
                    UNSET => UNSET,
                    row => self.free_row(needed, row, at),
                };
                self.items[at].slot = Some(Slot {
                    column: needed,
                    row,
                });
            }
        }
        // then the new items' rows, once the columns hold: near their neighbours', the heaviest
        // first (the most relations on the Folio; among cards with none, the most lines), so
        // that they get the rows they want and the lighter ones make room. Ties keep the order
        // the items came in, which follows the relations as they were sent.
        fresh.sort_by_key(|&at| {
            let relations = neighbours[at].len();
            let lines = if relations == 0 {
                self.items[at].lines
            } else {
                0
            };
            Reverse((relations, lines))
        });
        for at in fresh {
            let Some(Slot { column, .. }) = self.items[at].slot else {
                continue;
            };
            let rows: Vec<i32> = neighbours[at]
                .iter()
                .filter_map(|&other| self.items[other].slot.map(|slot| slot.row))
                .filter(|&row| row != UNSET)
                .collect();
            let wanted = if rows.is_empty() {
                self.items
                    .iter()
                    .filter_map(|item| item.slot)
                    .filter(|slot| slot.column == column && slot.row != UNSET)
                    .map(|slot| slot.row + 1)
                    .max()
                    .unwrap_or(0)
            } else {
                let sum: i32 = rows.iter().sum();
                (sum as f64 / rows.len() as f64).round() as i32
            };
            let row = self.free_row(column, wanted, at);
            self.items[at].slot = Some(Slot { column, row });
        }
        // the first column is 0
        let least = self
            .items
            .iter()
            .filter_map(|item| item.slot.map(|slot| slot.column))
            .min()
            .unwrap_or(0);
        if least != 0 {
            for item in &mut self.items {
                if let Some(slot) = &mut item.slot {
                    slot.column -= least;
                }
            }
        }
        let after: Vec<Option<Slot>> = self.items.iter().map(|item| item.slot).collect();
        before != after
    }

    /// The column with the fewest cards (the leftmost of those), 0 on an empty page.
    fn emptiest_column(&self) -> i32 {
        let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
        for slot in self.items.iter().filter_map(|item| item.slot) {
            *counts.entry(slot.column).or_default() += 1;
        }
        counts
            .iter()
            .min_by_key(|&(column, count)| (*count, *column))
            .map_or(0, |(&column, _)| column)
    }

    /// The free row of `column` nearest `wanted` (below it first), for `at`.
    fn free_row(&self, column: i32, wanted: i32, at: usize) -> i32 {
        let taken: HashSet<i32> = self
            .items
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != at)
            .filter_map(|(_, item)| item.slot)
            .filter(|slot| slot.column == column && slot.row != UNSET)
            .map(|slot| slot.row)
            .collect();
        let wanted = wanted.max(0);
        for distance in 0.. {
            for row in [wanted + distance, wanted - distance] {
                if row >= 0 && !taken.contains(&row) {
                    return row;
                }
            }
        }
        unreachable!()
    }
}

/// The strongly connected components of a directed graph of `n` nodes (Tarjan's, iterative):
/// each node's component number.
fn components(n: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(from, to) in edges {
        next[from].push(to);
    }
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0; n];
    let mut on_stack = vec![false; n];
    let mut stack = Vec::new();
    let mut component = vec![usize::MAX; n];
    let mut count = 0;
    let mut counter = 0;
    for start in 0..n {
        if index[start] != usize::MAX {
            continue;
        }
        let mut calls: Vec<(usize, usize)> = vec![(start, 0)];
        index[start] = counter;
        low[start] = counter;
        counter += 1;
        stack.push(start);
        on_stack[start] = true;
        while let Some(top) = calls.last_mut() {
            let node = top.0;
            if top.1 < next[node].len() {
                let child = next[node][top.1];
                top.1 += 1;
                if index[child] == usize::MAX {
                    index[child] = counter;
                    low[child] = counter;
                    counter += 1;
                    stack.push(child);
                    on_stack[child] = true;
                    calls.push((child, 0));
                } else if on_stack[child] {
                    low[node] = low[node].min(index[child]);
                }
                continue;
            }
            calls.pop();
            if let Some(&(parent, _)) = calls.last() {
                low[parent] = low[parent].min(low[node]);
            }
            if low[node] == index[node] {
                while let Some(member) = stack.pop() {
                    on_stack[member] = false;
                    component[member] = count;
                    if member == node {
                        break;
                    }
                }
                count += 1;
            }
        }
    }
    component
}

/// The nodes in an order where every edge between components goes forward (Kahn's, the lowest
/// node first among those ready).
fn topological(n: usize, edges: &[(usize, usize)], component: &[usize]) -> Vec<usize> {
    let mut incoming = vec![0usize; n];
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(from, to) in edges {
        if component[from] != component[to] {
            next[from].push(to);
            incoming[to] += 1;
        }
    }
    // a component is ready when none of its members waits on another component
    let mut waiting: HashMap<usize, usize> = HashMap::new();
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (node, (&c, &count)) in component.iter().zip(&incoming).enumerate() {
        *waiting.entry(c).or_default() += count;
        members.entry(c).or_default().push(node);
    }
    let first = |c: usize| members[&c][0];
    let mut ready: BinaryHeap<Reverse<(usize, usize)>> = waiting
        .iter()
        .filter(|&(_, &count)| count == 0)
        .map(|(&c, _)| Reverse((first(c), c)))
        .collect();
    let mut out = Vec::with_capacity(n);
    while let Some(Reverse((_, c))) = ready.pop() {
        for &node in &members[&c] {
            out.push(node);
            for &to in &next[node] {
                let count = waiting.get_mut(&component[to]).expect("a component");
                *count -= 1;
                if *count == 0 {
                    ready.push(Reverse((first(component[to]), component[to])));
                }
            }
        }
    }
    out
}

/// The row of a new item while the columns settle.
const UNSET: i32 = i32::MIN;
