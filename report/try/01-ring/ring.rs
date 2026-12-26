// A job queue on a ring buffer. `ring jobs.txt` reads a script of commands:
//   push N..   put jobs at the back     pop K    take K from the front
//   room N     make sure N more fit     sum      print the jobs waiting and their sum
use std::{env, fs};

struct Ring {
    slots: Vec<i64>,
    cap: usize,
    head: usize,
    len: usize,
}

impl Ring {
    fn new(cap: usize) -> Ring {
        Ring { slots: vec![0; cap], cap, head: 0, len: 0 }
    }

    fn at(&self, i: usize) -> usize {
        (self.head + i) % self.cap
    }

    fn is_contiguous(&self) -> bool {
        self.head + self.len <= self.cap
    }

    fn push(&mut self, value: i64) {
        if self.len == self.cap {
            let old = self.cap;
            self.grow_to(old * 2, old);
        }
        let at = self.at(self.len);
        self.slots[at] = value;
        self.len += 1;
    }

    fn pop(&mut self) -> Option<i64> {
        if self.len == 0 {
            return None;
        }
        let value = self.slots[self.head];
        self.head = self.at(1);
        self.len -= 1;
        Some(value)
    }

    fn reserve(&mut self, more: usize) {
        let old = self.cap;
        let needed = self.len + more;
        if needed <= old {
            return;
        }
        let mut cap = old.max(1);
        while cap < needed {
            cap *= 2;
        }
        self.grow_to(cap, self.len);
    }

    /// Makes room for `cap` slots; the jobs that wrapped around move behind the others.
    fn grow_to(&mut self, cap: usize, old_cap: usize) {
        self.slots.resize(cap, 0);
        self.cap = cap;
        self.unwrap_tail(old_cap);
    }

    fn unwrap_tail(&mut self, old_cap: usize) {
        if self.head + self.len <= old_cap {
            return;
        }
        let wrapped = self.head + self.len - old_cap;
        for i in 0..wrapped {
            self.slots[old_cap + i] = self.slots[i];
            self.slots[i] = 0;
        }
    }

    fn sum(&self) -> i64 {
        let mut total = 0;
        for i in 0..self.len {
            total += self.slots[self.at(i)];
        }
        total
    }
}

struct Stats {
    pushed: i64,
    popped: i64,
    lines: usize,
}

fn run(line: &str, ring: &mut Ring, stats: &mut Stats) {
    let mut words = line.split_whitespace();
    let command = words.next().unwrap_or("");
    let numbers: Vec<i64> = words.filter_map(|w| w.parse().ok()).collect();
    match command {
        "push" => {
            for n in numbers {
                ring.push(n);
                stats.pushed += n;
            }
        }
        "pop" => {
            for _ in 0..numbers[0] {
                if let Some(job) = ring.pop() {
                    stats.popped += job;
                }
            }
        }
        "room" => ring.reserve(numbers[0] as usize),
        "sum" => println!("{} jobs waiting, {} in all", ring.len, ring.sum()),
        _ => {}
    }
    stats.lines += 1;
}

fn main() {
    let path = env::args().nth(1).unwrap_or("jobs.txt".into());
    let script = fs::read_to_string(path).expect("no script");
    let mut ring = Ring::new(8);
    let mut stats = Stats { pushed: 0, popped: 0, lines: 0 };
    for line in script.lines() {
        run(line, &mut ring, &mut stats);
    }
    let expected = stats.pushed - stats.popped;
    println!(
        "after {} lines: {} (expected {}), {}",
        stats.lines,
        ring.sum(),
        expected,
        if ring.is_contiguous() { "in one piece" } else { "wrapped" }
    );
}
