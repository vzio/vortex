//! The per-line breakpoint engine: hidden breakpoints on every executable line of the code the
//! follow mode covers, so the program runs (`continue`) and stops at each line, and Vortex decides
//! at each hit whether to pause there or continue, and when. The state is `vortex-view`'s
//! `debug::engine`; this module installs the breakpoints, lifts and restores them for full-speed
//! runs, and takes the hits.
//!
//! **Which lines.** The files: in `own` mode every source file of the session's languages under
//! the folders of your code (git-tracked and untracked, not ignored); `lib` and `std` (work in
//! progress) add the sources the adapter lists (`loadedSources`) and the files of the frames
//! seen. The lines of each file: DAP `breakpointLocations` where the adapter offers it and answers
//! with lines; else a breakpoint on every line, keeping the ones the adapter verifies on the line
//! asked for (adapters move a breakpoint on a line without code to the next line with code: those
//! duplicates are dropped). A line where you have a breakpoint gets no hidden one: adapters merge
//! two breakpoints on a line into one.
//!
//! **Merged with yours.** `setBreakpoints` replaces every breakpoint of a source, so each request
//! carries your breakpoints first and the hidden ones after; the answer is split the same way.
//!
//! **At each hit.** Where a hit is comes from its breakpoint id. Hits of threads nobody watches
//! are continued by the DAP client itself (`vortex_dap::hits`) and only recorded here; the
//! spectated thread's hits stop and show; your breakpoints go through
//! [`vortex_view::debug::engine::breakpoint_pauses`].

use std::time::Duration;

mod fast;
mod files;
mod hits;
mod install;
mod send;

pub use fast::*;
pub use files::*;
pub use hits::*;
pub use install::*;
use send::*;

/// How long `breakpointLocations` may take before a file falls back to verifying a breakpoint
/// on every line (js-debug answers only once the script is loaded).
const LOCATIONS_TIMEOUT: Duration = Duration::from_millis(1000);
/// How long a file's `setBreakpoints` may take: lldb-dap takes over 20 seconds (the usual
/// limit) for a big file of a big program once it runs, and a request that gives up still sets
/// its breakpoints, under ids nobody knows (their hits would stop playback as strangers).
const SEND_TIMEOUT: Duration = Duration::from_secs(300);
/// How long `loadedSources` may take.
const SOURCES_TIMEOUT: Duration = Duration::from_millis(2000);
/// At most this many files get hidden breakpoints.
const MAX_FILES: usize = 5000;
/// Requests in flight at once while installing: adapters answer them one by one (lldb-dap), and
/// a request that waits too long behind the others times out.
const IN_FLIGHT: usize = 4;
/// At most this many breakpoints in one `setBreakpoints`: about 60 KB of JSON. lldb-dap 21 can't
/// read a request over 64 KiB (it ends the session); a file with more executable lines gets
/// hidden breakpoints on its first lines only, and says so.
pub const MAX_REQUEST_LINES: usize = 4000;
