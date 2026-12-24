//! Searching the bytes of a file for a pattern, off the main thread.
//!
//! A file can be of any size, so no key waits for a search. What the view has read already is
//! looked through at once ([`HexBuffer::find_near`]); past it, a [`Haystack`] (the file and the
//! bytes overwritten, as they were when the search began) goes to another thread, which counts
//! what it has read in a [`Progress`] and stops when it is told to.

use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

use super::{read_at, Held, HexBuffer, Source};

/// The size of the chunks a search reads: it looks whether to stop between two.
const CHUNK: usize = 1024 * 1024;

/// A match: where it is, and whether the search went around the end of the file to find it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub at: u64,
    pub wrapped: bool,
}

/// How far a search is, and whether it is to go on. Shared by the search and who waits for it.
#[derive(Debug, Default)]
pub struct Progress {
    read: AtomicU64,
    stopped: AtomicBool,
}

impl Progress {
    /// The bytes read so far.
    pub fn read(&self) -> u64 {
        self.read.load(Ordering::Relaxed)
    }

    /// Tells the search to stop: it reads at most the chunk it is at.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

/// What a search under way looks for, kept by the view that waits for it. Dropping it stops the
/// search.
#[derive(Debug)]
pub struct Searching {
    pub pattern: Vec<u8>,
    pub forward: bool,
    /// The matches to go on to once this one is found (`n` again meanwhile).
    pub more: usize,
    pub progress: Arc<Progress>,
}

impl Drop for Searching {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

/// Where a search starts and what it looks for.
#[derive(Debug, Clone)]
pub struct Query {
    pub pattern: Vec<u8>,
    /// Forward, a match starts there or after it; backward, before it.
    pub from: u64,
    pub forward: bool,
    /// Which match it is after: the first, the second...
    pub nth: usize,
}

/// The bytes of a [`HexBuffer`] as they are now, to search on another thread.
pub struct Haystack {
    bytes: Held,
    len: u64,
    /// The bytes overwritten and not yet written.
    edits: BTreeMap<u64, u8>,
}

impl Haystack {
    /// The match `query` asks for, wrapping around the end of the file, as `each_chunk` is called
    /// after every chunk read. `None` when there is none, or `progress` was told to stop.
    pub fn find(
        &self,
        query: &Query,
        progress: &Progress,
        mut each_chunk: impl FnMut(),
    ) -> Option<Found> {
        let mut found: Option<Found> = None;
        for _ in 0..query.nth.max(1) {
            let from = match found {
                None => query.from,
                Some(found) if query.forward => found.at + 1,
                Some(found) => found.at,
            };
            let next = self.next(
                &query.pattern,
                from,
                query.forward,
                progress,
                &mut each_chunk,
            )?;
            // the only match there is: going around again and again finds it every time
            let alone = found.is_some_and(|found| found.at == next.at);
            found = Some(Found {
                at: next.at,
                wrapped: next.wrapped || found.is_some_and(|found| found.wrapped),
            });
            if alone {
                break;
            }
        }
        found
    }

    fn next(
        &self,
        pattern: &[u8],
        from: u64,
        forward: bool,
        progress: &Progress,
        each_chunk: &mut dyn FnMut(),
    ) -> Option<Found> {
        if pattern.is_empty() || pattern.len() as u64 > self.len {
            return None;
        }
        let from = from.min(self.len);
        let mut part = |start, end| match forward {
            true => self.forward(pattern, start, end, progress, each_chunk),
            false => self.backward(pattern, start, end, progress, each_chunk),
        };
        let parts = match forward {
            true => [
                (from, self.len),
                (0, (from + pattern.len() as u64 - 1).min(self.len)),
            ],
            false => [(0, from), (from, self.len)],
        };
        let first = part(parts[0].0, parts[0].1);
        let wrapped = first.is_none();
        first
            .or_else(|| part(parts[1].0, parts[1].1))
            .map(|at| Found { at, wrapped })
    }

    /// The first match that lies entirely in `start..end`.
    fn forward(
        &self,
        pattern: &[u8],
        start: u64,
        end: u64,
        progress: &Progress,
        each_chunk: &mut dyn FnMut(),
    ) -> Option<u64> {
        let finder = memchr::memmem::Finder::new(pattern);
        let overlap = pattern.len() - 1;
        let mut chunk = vec![0; CHUNK.min(end.saturating_sub(start) as usize) + overlap];
        let mut at = start;
        while at + pattern.len() as u64 <= end && !progress.is_stopped() {
            let want = ((end - at) as usize).min(chunk.len());
            let n = self.read(at, &mut chunk[..want]);
            if let Some(found) = finder.find(&chunk[..n]) {
                return Some(at + found as u64);
            }
            if n < pattern.len() {
                return None;
            }
            at += (n - overlap) as u64;
            progress
                .read
                .fetch_add((n - overlap) as u64, Ordering::Relaxed);
            each_chunk();
        }
        None
    }

    /// The last match that starts in `start..end` (and may end after it).
    fn backward(
        &self,
        pattern: &[u8],
        start: u64,
        end: u64,
        progress: &Progress,
        each_chunk: &mut dyn FnMut(),
    ) -> Option<u64> {
        let finder = memchr::memmem::FinderRev::new(pattern);
        let overlap = pattern.len() as u64 - 1;
        let mut chunk = vec![0; CHUNK.min((end - start) as usize) + overlap as usize];
        let mut chunk_end = end;
        while chunk_end > start && !progress.is_stopped() {
            let chunk_start = chunk_end.saturating_sub(CHUNK as u64).max(start);
            let read_end = (chunk_end + overlap).min(self.len);
            let n = self.read(chunk_start, &mut chunk[..(read_end - chunk_start) as usize]);
            if let Some(found) = finder.rfind(&chunk[..n]) {
                return Some(chunk_start + found as u64);
            }
            progress
                .read
                .fetch_add(chunk_end - chunk_start, Ordering::Relaxed);
            chunk_end = chunk_start;
            each_chunk();
        }
        None
    }

    /// Reads the bytes from `offset` into `buf`, overwritten bytes included.
    fn read(&self, offset: u64, buf: &mut [u8]) -> usize {
        let n = match &self.bytes {
            Held::File(file) => read_at(file, offset, buf),
            Held::Bytes(bytes) => {
                let bytes = &bytes[(offset as usize).min(bytes.len())..];
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                n
            }
        };
        for (&at, &byte) in self.edits.range(offset..offset + n as u64) {
            buf[(at - offset) as usize] = byte;
        }
        n
    }
}

/// What [`HexBuffer::find_near`] knows without reading the file.
#[derive(Debug, PartialEq, Eq)]
pub enum Near {
    Found(Found),
    /// The whole file was looked through: it has none.
    Nowhere,
    /// Not in the bytes read already: the file is to be read.
    Further,
}

impl HexBuffer {
    /// Its bytes as they are now, to search on another thread. `None` for a program's memory,
    /// which is searched as far as it was read ([`Self::find_near`]).
    pub fn haystack(&self) -> Option<Haystack> {
        let Source::Held(bytes) = &self.source else {
            return None;
        };
        Some(Haystack {
            bytes: bytes.clone(),
            len: self.len,
            edits: self.edits.clone(),
        })
    }

    /// The match `query` asks for as far as the bytes read already tell (the window around the
    /// screen, a program's memory read so far): the file is not read.
    pub fn find_near(&self, query: &Query) -> Near {
        let len = query.pattern.len() as u64;
        if len == 0 || len > self.len {
            return Near::Nowhere;
        }
        if let Source::Debuggee(memory) = &self.source {
            let matches = self.matches_in_memory(memory, &query.pattern);
            return nth_of(&matches, query).map_or(Near::Nowhere, Near::Found);
        }
        let (start, bytes) = self.read_already();
        if start == 0 && bytes.len() as u64 == self.len {
            let all = Haystack {
                bytes: Held::Bytes(Arc::new(bytes)),
                len: self.len,
                edits: BTreeMap::new(),
            };
            let found = all.find(query, &Progress::default(), || {});
            return found.map_or(Near::Nowhere, Near::Found);
        }
        // a part of the file: only a match in one stretch with where the search starts is the next
        let end = start + bytes.len() as u64;
        if query.nth > 1 || !(start..=end).contains(&query.from) {
            return Near::Further;
        }
        let from = (query.from - start) as usize;
        let at = match query.forward {
            true => memchr::memmem::find(&bytes[from..], &query.pattern).map(|at| from + at),
            false => {
                let last = (from + query.pattern.len() - 1).min(bytes.len());
                memchr::memmem::rfind(&bytes[..last], &query.pattern)
            }
        };
        at.map_or(Near::Further, |at| {
            Near::Found(Found {
                at: start + at as u64,
                wrapped: false,
            })
        })
    }

    /// Whether `pattern` is at `offset` now.
    pub fn is_at(&self, pattern: &[u8], offset: u64) -> bool {
        self.bytes(offset..offset + pattern.len() as u64) == pattern
    }

    /// The matches in a debugged program's memory: the address space is too big to read through,
    /// so in the bytes read so far (around where the view has been).
    fn matches_in_memory(&self, memory: &super::MemorySource, pattern: &[u8]) -> Vec<u64> {
        let mut matches = Vec::new();
        for (start, mut bytes) in memory.runs() {
            for (i, byte) in bytes.iter_mut().enumerate() {
                if let Some(&edited) = self.edits.get(&(start + i as u64)) {
                    *byte = edited;
                }
            }
            matches.extend(memchr::memmem::find_iter(&bytes, pattern).map(|at| start + at as u64));
        }
        matches
    }
}

/// The match of `matches`, in their order, that `query` asks for, going around.
fn nth_of(matches: &[u64], query: &Query) -> Option<Found> {
    let count = matches.len();
    let nth = query.nth.max(1) - 1;
    let before = matches.partition_point(|&at| at < query.from);
    // how many there are before going around
    let ahead = if query.forward {
        count - before
    } else {
        before
    };
    let index = match query.forward {
        true => (before + nth) % count.max(1),
        false => (before + count - 1 + count - nth % count.max(1)) % count.max(1),
    };
    matches.get(index).map(|&at| Found {
        at,
        wrapped: nth >= ahead,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(pattern: &[u8], from: u64, forward: bool, nth: usize) -> Query {
        Query {
            pattern: pattern.to_vec(),
            from,
            forward,
            nth,
        }
    }

    fn found(at: u64, wrapped: bool) -> Option<Found> {
        Some(Found { at, wrapped })
    }

    /// A match on every side of the chunks' edges, in both directions.
    #[test]
    fn finds_across_chunks() {
        let mut bytes = vec![0u8; 3 * CHUNK + 100];
        let at = CHUNK as u64 - 2;
        bytes[at as usize..at as usize + 4].copy_from_slice(b"IHDR");
        bytes[10..14].copy_from_slice(b"IHDR");
        let haystack = HexBuffer::from_bytes(bytes).haystack().unwrap();
        let progress = Progress::default();
        let find = |pattern: &[u8], from, forward| {
            haystack.find(&query(pattern, from, forward, 1), &progress, || {})
        };
        assert_eq!(find(b"IHDR", 0, true), found(10, false));
        assert_eq!(find(b"IHDR", 11, true), found(at, false));
        assert_eq!(find(b"IHDR", at + 1, true), found(10, true));
        assert_eq!(find(b"IHDR", at, false), found(10, false));
        assert_eq!(find(b"IHDR", 10, false), found(at, true));
        assert_eq!(find(b"nope", 0, true), None);
    }

    #[test]
    fn counts_go_from_match_to_match() {
        let haystack = HexBuffer::from_bytes(b"a..a..a..".to_vec())
            .haystack()
            .unwrap();
        let progress = Progress::default();
        let find = |from, forward, nth| {
            let query = query(b"a", from, forward, nth);
            let all = nth_of(&[0, 3, 6], &query);
            assert_eq!(haystack.find(&query, &progress, || {}), all, "{query:?}");
            all
        };
        assert_eq!(find(1, true, 1), found(3, false));
        assert_eq!(find(1, true, 2), found(6, false));
        assert_eq!(find(1, true, 3), found(0, true));
        assert_eq!(find(1, true, 4), found(3, true));
        assert_eq!(find(6, false, 1), found(3, false));
        assert_eq!(find(6, false, 2), found(0, false));
        assert_eq!(find(6, false, 3), found(6, true));
        // the only one there is
        let one = HexBuffer::from_bytes(b"x.".to_vec()).haystack().unwrap();
        let query = query(b"x", 1, true, usize::MAX);
        assert_eq!(one.find(&query, &progress, || {}), found(0, true));
    }

    #[test]
    fn stops_when_told_to() {
        let haystack = HexBuffer::from_bytes(vec![0; 4 * CHUNK])
            .haystack()
            .unwrap();
        let progress = Progress::default();
        let mut chunks = 0;
        let query = query(b"nope", 0, true, 1);
        assert_eq!(
            haystack.find(&query, &progress, || {
                chunks += 1;
                progress.stop();
            }),
            None
        );
        assert_eq!((chunks, progress.read()), (1, CHUNK as u64));
    }

    /// The bytes overwritten since a search began aren't in it, the ones before are.
    #[test]
    fn overwritten_bytes_are_searched() {
        let mut buffer = HexBuffer::from_bytes(vec![0; 64]);
        buffer.overwrite(20, 0xbe);
        buffer.overwrite(21, 0xef);
        assert_eq!(
            buffer.find_near(&query(&[0xbe, 0xef], 0, true, 1)),
            Near::Found(Found {
                at: 20,
                wrapped: false
            })
        );
        assert!(buffer.is_at(&[0xbe, 0xef], 20));
        assert_eq!(buffer.find_near(&query(b"nope", 0, true, 1)), Near::Nowhere);
    }

    /// In a big file, only what was read is looked through at once.
    #[test]
    fn near_is_what_was_read() {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"....IHDR....IHDR").unwrap();
        file.as_file().set_len(1 << 30).unwrap();
        file.seek(SeekFrom::End(-4)).unwrap();
        file.write_all(b"IEND").unwrap();
        let buffer = HexBuffer::open(file.path()).unwrap();
        // nothing was read yet
        assert_eq!(buffer.find_near(&query(b"IHDR", 0, true, 1)), Near::Further);
        buffer.byte(0);
        assert_eq!(
            buffer.find_near(&query(b"IHDR", 5, true, 1)),
            Near::Found(Found {
                at: 12,
                wrapped: false
            })
        );
        assert_eq!(
            buffer.find_near(&query(b"IHDR", 12, false, 1)),
            Near::Found(Found {
                at: 4,
                wrapped: false
            })
        );
        for further in [
            query(b"IHDR", 13, true, 1),
            query(b"IHDR", 4, false, 1),
            query(b"IEND", 0, true, 1),
        ] {
            assert_eq!(buffer.find_near(&further), Near::Further, "{further:?}");
        }
    }
}
