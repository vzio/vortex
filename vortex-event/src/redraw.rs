//! Signals that control when/if the editor redraws

use std::future::Future;

use parking_lot::{RwLock, RwLockReadGuard};
use tokio::sync::Notify;

use crate::runtime_local;

// Process-wide: any task asks for a frame, whatever it knows of the editor.
runtime_local! {
    /// A `Notify` instance that can be used to (asynchronously) request
    /// the editor to render a new frame.
    static REDRAW_NOTIFY: Notify = Notify::const_new();

    /// Requests a frame that is due now, see [`request_frame`].
    static FRAME_NOTIFY: Notify = Notify::const_new();

    /// A `RwLock` that prevents the next frame from being
    /// drawn until an exclusive (write) lock can be acquired.
    /// This allows asynchronous tasks to acquire `non-exclusive`
    /// locks (read) to prevent the next frame from being drawn
    /// until a certain computation has finished.
    static RENDER_LOCK: RwLock<()> = RwLock::new(());
}

pub type RenderLockGuard = RwLockReadGuard<'static, ()>;

/// Requests that the editor is redrawn. The redraws are debounced (currently to
/// 30FPS) so this can be called many times without causing a ton of frames to
/// be rendered.
pub fn request_redraw() {
    REDRAW_NOTIFY.notify_one();
}

/// Returns a future that will yield once a redraw has been asynchronously
/// requested using [`request_redraw`].
pub fn redraw_requested() -> impl Future<Output = ()> {
    REDRAW_NOTIFY.notified()
}

/// Requests a frame at once, not debounced as with [`request_redraw`]: for an animation, which
/// times its frames itself and asks for one at a time.
pub fn request_frame() {
    FRAME_NOTIFY.notify_one();
}

/// Returns a future that will yield once a frame has been requested using [`request_frame`].
pub fn frame_requested() -> impl Future<Output = ()> {
    FRAME_NOTIFY.notified()
}

/// Requests taken back with [`take_requests`], to make again.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Requests {
    redraw: bool,
    frame: bool,
}

impl Requests {
    /// Makes the same requests again.
    pub fn repeat(self) {
        if self.redraw {
            request_redraw();
        }
        if self.frame {
            request_frame();
        }
    }
}

/// Takes back what was requested and not answered with a frame yet.
pub fn take_requests() -> Requests {
    let take = |notify: &Notify| {
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.enable()
    };
    Requests {
        redraw: take(&REDRAW_NOTIFY),
        frame: take(&FRAME_NOTIFY),
    }
}

/// Wait until all locks acquired with [`lock_frame`] have been released.
/// This function is called before rendering and is intended to allow the frame
/// to wait for async computations that should be included in the current frame.
pub fn start_frame() {
    drop(RENDER_LOCK.write());
    // this frame answers what was asked until now
    let _ = take_requests();
}

/// Acquires the render lock which will prevent the next frame from being drawn
/// until the returned guard is dropped.
pub fn lock_frame() -> RenderLockGuard {
    RENDER_LOCK.read()
}

/// A zero sized type that requests a redraw via [request_redraw] when the type [Drop]s.
pub struct RequestRedrawOnDrop;

impl Drop for RequestRedrawOnDrop {
    fn drop(&mut self) {
        request_redraw();
    }
}

#[cfg(all(test, not(feature = "integration_test")))]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_taken_once_and_can_be_made_again() {
        let none = Requests {
            redraw: false,
            frame: false,
        };
        let _ = take_requests();
        assert_eq!(take_requests(), none);
        request_redraw();
        request_redraw();
        let taken = take_requests();
        assert_eq!((taken.redraw, taken.frame), (true, false));
        assert_eq!(take_requests(), none);
        taken.repeat();
        assert_eq!(take_requests(), taken);
        request_frame();
        start_frame();
        assert_eq!(take_requests(), none);
    }
}
