//! The room between two layers, where lines turn.
//!
//! A net has pins on the layer above and on the one below. One whose pins are all in one column
//! goes straight; any other gets a **track**, where it runs across. No two nets share a stretch
//! of a track, and a net that comes down in the column where another leaves is on a track before
//! it, so two nets only ever cross at right angles. The tracks are ordered so that few do.

/// The lines of one net through a channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Net {
    /// The columns where it comes from the layer above, and where it goes to the one below.
    pub tops: Vec<i32>,
    pub bottoms: Vec<i32>,
    /// Its track; one that has two goes from the first to the second in a column between.
    track: Option<i32>,
    second: Option<(i32, i32)>,
}

impl Net {
    fn is_straight(&self) -> bool {
        self.tops.len() == 1 && self.tops == self.bottoms
    }

    /// The tracks a line from `top` to `bottom` takes, and the column where each is left.
    pub fn path(&self, top: i32, bottom: i32) -> Vec<(i32, i32)> {
        match (self.track, self.second) {
            (Some(track), Some((column, second))) => vec![(track, column), (second, bottom)],
            (Some(track), None) if top != bottom || !self.is_straight() => vec![(track, bottom)],
            _ => Vec::new(),
        }
    }
}

/// A run across on one track.
struct Run {
    net: usize,
    /// The columns where it goes up and down.
    tops: Vec<i32>,
    bottoms: Vec<i32>,
    start: i32,
    end: i32,
    second: bool,
}

impl Run {
    fn new(net: usize, tops: Vec<i32>, bottoms: Vec<i32>, second: bool) -> Self {
        let ends = || tops.iter().chain(&bottoms).copied();
        Self {
            net,
            start: ends().min().unwrap_or(0),
            end: ends().max().unwrap_or(0),
            tops,
            bottoms,
            second,
        }
    }

    fn overlaps(&self, other: &Run) -> bool {
        // (corners of two nets don't touch)
        self.start <= other.end + 1 && other.start <= self.end + 1
    }

    /// The crossings if this run is before `other`.
    fn crossings_before(&self, other: &Run) -> i32 {
        let within = |pins: &[i32], run: &Run| {
            pins.iter()
                .filter(|&&pin| pin > run.start && pin < run.end)
                .count() as i32
        };
        within(&self.bottoms, other) + within(&other.tops, self)
    }

    /// Whether this run must be before `other`: it goes up in a column where `other` goes down.
    fn is_before(&self, other: &Run) -> bool {
        if self.net == other.net {
            return other.second;
        }
        self.tops.iter().any(|top| other.bottoms.contains(top))
    }
}

/// Gives each net that turns its track. Returns how many tracks there are.
pub fn route(nets: &mut [Net]) -> i32 {
    let mut runs: Vec<Run> = nets
        .iter()
        .enumerate()
        .filter(|(_, net)| !net.is_straight())
        .map(|(at, net)| Run::new(at, net.tops.clone(), net.bottoms.clone(), false))
        .collect();
    let mut pins: Vec<i32> = nets
        .iter()
        .flat_map(|net| net.tops.iter().chain(&net.bottoms).copied())
        .collect();
    pins.sort_unstable();
    pins.dedup();

    let mut tracks: Vec<Option<i32>> = vec![None; runs.len()];
    let mut order: Vec<usize> = Vec::new();
    // what must come before each run, and how much it would like to be early
    let mut waits: Vec<Vec<usize>> = Vec::new();
    let mut score: Vec<i32> = Vec::new();
    let weigh = |runs: &[Run]| {
        let n = runs.len();
        let mut waits = vec![Vec::new(); n];
        let mut score = vec![0; n];
        for a in 0..n {
            for b in a + 1..n {
                if !runs[a].overlaps(&runs[b]) {
                    continue;
                }
                let wish = runs[a].crossings_before(&runs[b]) - runs[b].crossings_before(&runs[a]);
                score[a] += wish;
                score[b] -= wish;
                if runs[a].is_before(&runs[b]) {
                    waits[b].push(a);
                }
                if runs[b].is_before(&runs[a]) {
                    waits[a].push(b);
                }
            }
        }
        (waits, score)
    };
    let mut fresh = true;
    let mut count = 0;
    while order.len() < runs.len() {
        if std::mem::take(&mut fresh) {
            (waits, score) = weigh(&runs);
        }
        let waiting = |run: usize| tracks[run].is_none();
        let ready = (0..runs.len())
            .filter(|&run| waiting(run) && waits[run].iter().all(|&other| !waiting(other)))
            .min_by_key(|&run| (score[run], runs[run].start, run));
        let Some(run) = ready else {
            // each waits for another: one of them takes two tracks, with a free column between
            let run = (0..runs.len())
                .find(|&run| waiting(run) && !runs[run].second)
                .expect("a second part waits for its first only");
            let middle = (runs[run].start + runs[run].end) / 2;
            let column = (0..)
                .flat_map(|step| [middle - step, middle + step])
                .find(|column| {
                    (column - 1..=column + 1).all(|near| pins.binary_search(&near).is_err())
                })
                .expect("there are columns without pins");
            let at = pins.partition_point(|&pin| pin < column);
            pins.insert(at, column);
            let bottoms = std::mem::replace(&mut runs[run].bottoms, vec![column]);
            let net = runs[run].net;
            let tops = std::mem::take(&mut runs[run].tops);
            runs[run] = Run::new(net, tops, vec![column], false);
            runs.push(Run::new(net, vec![column], bottoms, true));
            tracks.push(None);
            fresh = true;
            continue;
        };
        let before =
            |&&other: &&usize| runs[other].overlaps(&runs[run]) || waits[run].contains(&other);
        let track = order
            .iter()
            .filter(before)
            .filter_map(|&other| tracks[other])
            .max()
            .map_or(0, |track| track + 1);
        tracks[run] = Some(track);
        count = count.max(track + 1);
        order.push(run);
    }
    for (run, track) in runs.iter().zip(tracks) {
        let net = &mut nets[run.net];
        if run.second {
            net.second = Some((run.tops[0], track.unwrap_or(0)));
        } else {
            net.track = track;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(tops: &[i32], bottoms: &[i32]) -> Net {
        Net {
            tops: tops.to_vec(),
            bottoms: bottoms.to_vec(),
            ..Net::default()
        }
    }

    #[test]
    fn straight_lines_take_no_track() {
        assert_eq!(route(&mut [net(&[3], &[3]), net(&[9], &[9])]), 0);
    }

    #[test]
    fn one_that_leaves_a_column_is_before_the_one_that_takes_it() {
        let mut nets = [net(&[0], &[5]), net(&[5], &[10])];
        assert_eq!(route(&mut nets), 2);
        assert_eq!(nets[1].path(5, 10), [(0, 10)]);
        assert_eq!(nets[0].path(0, 5), [(1, 5)]);
    }

    #[test]
    fn two_that_change_places_get_past_each_other() {
        let mut nets = [net(&[0], &[10]), net(&[10], &[0])];
        assert_eq!(route(&mut nets), 3);
        let path = nets[0].path(0, 10);
        assert_eq!(path.len(), 2, "{nets:?}");
    }
}
