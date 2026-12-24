//! The values changed by hand at the stop where the program is: with `setVariable`, by writing
//! memory, or with an expression that changes them. Each keeps the value the program had left
//! there, so that nothing shown later says that the program changed it.

use std::collections::HashMap;

use super::{DebugState, ThreadKey, Tree, VarNode, VarPath, Watch};

/// A frame of a stopped thread: its index, 0 the top one.
pub type Frame = (ThreadKey, usize);

/// What was changed by hand since the program last moved.
#[derive(Debug, Default)]
pub struct ByHand {
    /// Counts the times the program moved.
    pub moves: u64,
    /// The values the program had left, by frame and path.
    left: HashMap<(Frame, VarPath), String>,
}

impl ByHand {
    pub fn moved(&mut self) {
        self.moves += 1;
        self.left.clear();
    }
}

/// Marks in `new` what differs from `old`, the same values before something was written. What was
/// marked already keeps the value the program left, and stays marked while it differs from it.
/// Returns whether anything differs.
pub fn mark_by_hand(new: &mut [VarNode], old: &[VarNode]) -> bool {
    let mut differs = false;
    for node in new {
        // two with the same name can't be told apart
        let mut before = old.iter().filter(|other| other.name == node.name);
        let (Some(before), None) = (before.next(), before.next()) else {
            continue;
        };
        node.changed = before.changed;
        if !node.error && !before.error {
            differs |= node.value != before.value;
            let left = before.by_hand.as_ref().unwrap_or(&before.value);
            node.by_hand = (*left != node.value).then(|| left.clone());
        }
        if let (Some(children), Some(before)) = (&mut node.children, &before.children) {
            differs |= mark_by_hand(children, before);
        }
    }
    differs
}

/// [`mark_by_hand`] of watches.
pub fn mark_watches(new: &mut [Watch], old: &[Watch]) -> bool {
    let mut differs = false;
    for watch in new {
        let before = old
            .iter()
            .find(|other| other.expression == watch.expression)
            .and_then(|other| other.node.as_ref());
        if let (Some(node), Some(before)) = (&mut watch.node, before) {
            differs |= mark_by_hand(std::slice::from_mut(node), std::slice::from_ref(before));
        }
    }
    differs
}

/// Takes the marks off values that another stop takes over.
pub fn unmark(nodes: &mut [VarNode]) {
    for node in nodes {
        node.by_hand = None;
        unmark(node.children.as_deref_mut().unwrap_or_default());
    }
}

fn each(node: &mut VarNode, path: VarPath, act: &mut impl FnMut(&VarPath, &mut VarNode)) {
    act(&path, node);
    for child in node.children.iter_mut().flatten() {
        let mut names = path.names.clone();
        names.push(child.name.clone());
        let tree = path.tree.clone();
        each(child, VarPath { tree, names }, act);
    }
}

impl DebugState {
    /// The program moved: what was changed by hand is what it goes on with, and an expression
    /// looked at for this stop only goes.
    pub fn moved(&mut self) {
        self.by_hand.moved();
        self.watches.retain(|watch| !watch.temporary);
    }

    fn each_live(&mut self, act: &mut impl FnMut(&VarPath, &mut VarNode)) {
        for scope in &mut self.scopes {
            let path = VarPath {
                tree: Tree::Scopes,
                names: vec![scope.name.clone()],
            };
            each(scope, path, act);
        }
        for (index, watch) in self.watches.iter_mut().enumerate() {
            let Some(node) = &mut watch.node else {
                continue;
            };
            let path = VarPath {
                tree: Tree::Watch(index),
                names: vec![watch.expression.clone()],
            };
            each(node, path, act);
        }
    }

    /// The values of frame `frame` were loaded again after something was written: marks what
    /// differs from `scopes` and `watches`, the values before. Returns whether anything does.
    pub fn written(&mut self, frame: Frame, scopes: &[VarNode], watches: &[Watch]) -> bool {
        let mut differs = mark_by_hand(&mut self.scopes, scopes);
        differs |= mark_watches(&mut self.watches, watches);
        let mut left = std::mem::take(&mut self.by_hand.left);
        self.each_live(&mut |path, node| {
            let key = (frame, path.clone());
            match &node.by_hand {
                Some(value) => left.insert(key, value.clone()),
                None => left.remove(&key),
            };
        });
        self.by_hand.left = left;
        differs
    }

    /// Marks the values shown of frame `frame` that were changed by hand at this stop.
    pub fn mark_live(&mut self, frame: Frame) {
        if self.by_hand.left.is_empty() {
            return;
        }
        let left = std::mem::take(&mut self.by_hand.left);
        self.each_live(&mut |path, node| {
            if let Some(value) = left.get(&(frame, path.clone())) {
                node.by_hand = (*value != node.value).then(|| value.clone());
            }
        });
        self.by_hand.left = left;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, value: &str) -> VarNode {
        VarNode {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_value_keeps_what_the_program_left() {
        let old = [var("a", "1"), var("b", "2")];
        let mut new = [var("a", "5"), var("b", "2")];
        assert!(mark_by_hand(&mut new, &old));
        assert_eq!(new[0].by_hand.as_deref(), Some("1"));
        assert_eq!(new[1].by_hand, None);
        // again: still what the program left
        let mut again = [var("a", "7"), var("b", "2")];
        assert!(mark_by_hand(&mut again, &new));
        assert_eq!(again[0].by_hand.as_deref(), Some("1"));
        // and back
        let mut back = [var("a", "1"), var("b", "2")];
        assert!(mark_by_hand(&mut back, &again));
        assert_eq!(back[0].by_hand, None);
    }

    fn frame(index: usize) -> Frame {
        let thread = serde_json::from_value(serde_json::json!(1)).unwrap();
        let session = vortex_dap::registry::DebugAdapterId::default();
        (ThreadKey { session, thread }, index)
    }

    #[test]
    fn the_marks_come_back_with_the_frame_and_go_when_the_program_moves() {
        let mut state = DebugState::default();
        let mut old = var("Locals", "");
        old.children = Some(vec![var("a", "1")]);
        let mut new = old.clone();
        new.children = Some(vec![var("a", "5")]);
        state.scopes = vec![new.clone()];
        assert!(state.written(frame(1), &[old], &[]));
        let mark = |state: &DebugState| {
            state.scopes[0].children.as_ref().unwrap()[0]
                .by_hand
                .clone()
        };
        assert_eq!(mark(&state).as_deref(), Some("1"));
        // loaded again: the same frame has it, another doesn't
        state.scopes = vec![new.clone()];
        state.mark_live(frame(0));
        assert_eq!(mark(&state), None);
        state.mark_live(frame(1));
        assert_eq!(mark(&state).as_deref(), Some("1"));
        state.moved();
        state.scopes = vec![new];
        state.mark_live(frame(1));
        assert_eq!(mark(&state), None);
    }
}
