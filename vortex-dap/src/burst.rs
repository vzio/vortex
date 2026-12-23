//! The `stopped` events of one stop. An adapter that stops every thread at once may report each
//! of them (lldb-dap): the threads that stopped now, and the ones that haven't moved since the
//! last stop, which are reported again as they were then. The hint not to move the focus
//! (`preserveFocusHint`) doesn't tell them apart: it is set on every thread but the one last
//! continued, whichever of them stopped the program. What tells them apart is whether a thread
//! is reported as it was at the last stop.
//!
//! So the client gathers the events of a stop ([`QUIET`]), drops the ones that are old news, and
//! only then decides: the program goes on when every thread that stopped is one to continue.

use std::collections::HashMap;
use std::time::Duration;

use crate::{
    events::StoppedBody,
    hits::{HitFilter, Taken},
    ThreadId,
};

/// How long nothing has to come after the last event of a stop. The events are sent back to
/// back, and an answered `threads` request comes first.
pub const QUIET: Duration = Duration::from_millis(1);

/// What was reported of each thread at the last stop.
#[derive(Debug, Default)]
pub struct LastStop(HashMap<ThreadId, (String, Vec<i32>)>);

/// Whether `body` may have others of the same stop around it.
pub fn may_have_others(body: &StoppedBody) -> bool {
    body.all_threads_stopped == Some(true)
        || (body.preserve_focus_hint == Some(true) && body.all_threads_stopped.is_none())
}

fn report(body: &StoppedBody) -> (String, Vec<i32>) {
    (
        body.reason.clone(),
        body.hit_breakpoint_ids.clone().unwrap_or_default(),
    )
}

/// The events of `burst` to hand to the editor, by index, in the order it gets them, with what
/// the client decided for each. The stop that matters most comes last: it takes the view.
///
/// `stepping`: the program was resumed by a step, not by a `continue`.
pub fn settle(
    burst: &[StoppedBody],
    last: &mut LastStop,
    filter: &HitFilter,
    stepping: bool,
) -> Vec<(usize, Option<Taken>)> {
    let news: Vec<bool> = burst
        .iter()
        .map(|body| match body.thread_id {
            Some(thread) => last.0.get(&thread) != Some(&report(body)),
            None => true,
        })
        .collect();
    let any = news.contains(&true);
    // with a breakpoint on every line, or after a step, a thread that moved is reported
    // otherwise than before; after a plain `continue` it can be back at the same breakpoint
    let telling = filter.enabled || stepping;
    let real = |index: usize| {
        let body = &burst[index];
        let frozen = body
            .thread_id
            .is_some_and(|thread| filter.frozen.contains(&thread));
        news[index]
            || (!telling && !frozen)
            || (!any
                && !frozen
                && (body.preserve_focus_hint != Some(true)
                    // a line that runs again and again: better to stop once more at one of your
                    // breakpoints than to miss it
                    || (!stepping && !filter.hidden(body))))
    };
    // a debugger steps a thread over the breakpoint it stands at. When another thread stops the
    // program at that moment, that one instruction is reported as a step, which nobody asked for
    let slipped = |index: usize| !stepping && burst[index].reason == "step";
    let mut kept: Vec<usize> = (0..burst.len())
        .filter(|index| real(*index) && !slipped(*index))
        .collect();
    if kept.is_empty() {
        kept = (0..burst.len()).collect();
    }
    last.0 = burst
        .iter()
        .filter_map(|body| Some((body.thread_id?, report(body))))
        .collect();
    let mut events: Vec<(usize, Option<Taken>)> = kept
        .into_iter()
        .map(|index| (index, filter.take(&burst[index])))
        .collect();
    events.sort_by_key(|(index, taken)| {
        let body = &burst[*index];
        let watched = match filter.watched {
            Some(thread) => body.thread_id == Some(thread),
            None => body.preserve_focus_hint != Some(true),
        };
        (
            taken.is_none(),
            !filter.hidden(body),
            // nothing is followed yet: the editor follows the first one it gets
            filter.pick && filter.hidden(body) && !watched,
            news[*index],
            watched,
        )
    });
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn thread(id: i64) -> ThreadId {
        serde_json::from_value(serde_json::json!(id)).unwrap()
    }

    fn stop(id: i64, ids: &[i32], hint: bool) -> StoppedBody {
        StoppedBody {
            reason: if ids.is_empty() { "step" } else { "breakpoint" }.into(),
            description: None,
            thread_id: Some(thread(id)),
            preserve_focus_hint: Some(hint),
            text: None,
            all_threads_stopped: Some(true),
            hit_breakpoint_ids: Some(ids.to_vec()),
        }
    }

    /// Hidden breakpoints 1 to 20, thread 1 watched; every other id is one of yours.
    fn lines() -> HitFilter {
        HitFilter {
            enabled: true,
            lines: HashSet::from_iter(1..=20),
            watched: Some(thread(1)),
            ..Default::default()
        }
    }

    const LINE: Option<Taken> = Some(Taken::Continued);

    #[test]
    fn a_thread_reported_as_before_is_old_news() {
        let mut last = LastStop::default();
        let filter = lines();
        let first = [stop(1, &[1], false), stop(2, &[11], true)];
        assert_eq!(
            settle(&first, &mut last, &filter, false),
            [(1, LINE), (0, None)]
        );
        // thread 1 was continued and hasn't moved yet: thread 2 stopped the program, though the
        // hint is on it
        let second = [stop(1, &[1], false), stop(2, &[12], true)];
        assert_eq!(settle(&second, &mut last, &filter, false), [(1, LINE)]);
        // one of your breakpoints, the same way
        let third = [stop(1, &[1], false), stop(2, &[30], true)];
        assert_eq!(settle(&third, &mut last, &filter, false), [(1, None)]);
        // and it isn't reported again while thread 2 stays there
        let fourth = [stop(1, &[2], false), stop(2, &[30], true)];
        assert_eq!(settle(&fourth, &mut last, &filter, false), [(0, None)]);
    }

    #[test]
    fn a_step_nobody_asked_for_is_no_stop() {
        // thread 1 was stepped over its breakpoint when thread 2 stopped the program
        let burst = [stop(1, &[], false), stop(2, &[11], true)];
        let settled = |stepping| settle(&burst, &mut LastStop::default(), &lines(), stepping);
        assert_eq!(settled(false), [(1, LINE)]);
        assert_eq!(settled(true).len(), 2);
    }

    #[test]
    fn your_breakpoint_comes_after_the_lines_of_the_same_stop() {
        let mut last = LastStop::default();
        let burst = [
            stop(1, &[1], false),
            stop(2, &[30], true),
            stop(3, &[11], true),
        ];
        assert_eq!(
            settle(&burst, &mut last, &lines(), false),
            [(2, LINE), (0, None), (1, None)]
        );
    }

    #[test]
    fn without_hidden_breakpoints_a_continue_can_come_back_to_the_same_breakpoint() {
        let mut last = LastStop::default();
        let off = HitFilter::default();
        let burst = [stop(1, &[30], false), stop(2, &[30], true)];
        assert_eq!(settle(&burst, &mut last, &off, false).len(), 2);
        assert_eq!(settle(&burst, &mut last, &off, false).len(), 2);
        // a step of thread 1 leaves thread 2 there
        let step = [stop(1, &[], false), stop(2, &[30], true)];
        for _ in 0..2 {
            assert_eq!(settle(&step, &mut last, &off, true), [(0, None)]);
        }
        // the thread that moved goes last
        let burst = [stop(1, &[31], false), stop(2, &[30], true)];
        assert_eq!(
            settle(&burst, &mut last, &off, false),
            [(1, None), (0, None)]
        );
    }

    #[test]
    fn a_stop_is_never_dropped_whole() {
        let mut last = LastStop::default();
        let filter = lines();
        let same = [stop(2, &[11], true)];
        settle(&same, &mut last, &filter, false);
        assert_eq!(settle(&same, &mut last, &filter, false), [(0, LINE)]);
    }
}
