//! The editor's event loop: waiting for the next event, its idle and redraw timers, and the
//! writes in flight.

use futures_util::StreamExt;

use tokio::time::{Duration, Instant};

use anyhow::bail;

use super::{Editor, EditorEvent};

impl Editor {
    pub fn clear_idle_timer(&mut self) {
        // equivalent to internal Instant::far_future() (30 years)
        self.idle_timer
            .as_mut()
            .reset(Instant::now() + Duration::from_secs(86400 * 365 * 30));
    }

    pub fn reset_idle_timer(&mut self) {
        let config = self.config();
        self.idle_timer
            .as_mut()
            .reset(Instant::now() + config.idle_timeout);
    }

    pub async fn wait_event(&mut self) -> EditorEvent {
        // the loop only runs once or twice and would be better implemented with a recursion + const generic
        // however due to limitations with async functions that can not be implemented right now
        loop {
            tokio::select! {
                biased;

                Some(event) = self.saving.next() => {
                    return EditorEvent::DocumentSaved(event)
                }
                Some(config_event) = self.config_events.1.recv() => {
                    return EditorEvent::ConfigEvent(config_event)
                }
                Some(message) = self.language_servers.incoming.next() => {
                    return EditorEvent::LanguageServerMessage(message)
                }
                Some(event) = self.debug.adapters.incoming.next() => {
                    return EditorEvent::DebuggerEvent(event)
                }

                _ = vortex_event::redraw_requested() => {
                    if !self.needs_redraw {
                        self.needs_redraw = true;
                        let timeout = Instant::now() + Duration::from_millis(33);
                        if timeout < self.redraw_timer.deadline() {
                            self.redraw_timer.as_mut().reset(timeout)
                        }
                    }
                }

                _ = vortex_event::frame_requested() => {
                    return EditorEvent::Redraw
                }

                _ = &mut self.redraw_timer  => {
                    self.redraw_timer.as_mut().reset(Instant::now() + Duration::from_secs(86400 * 365 * 30));
                    // unless something else drew it meanwhile
                    if self.needs_redraw {
                        return EditorEvent::Redraw
                    }
                }
                _ = &mut self.idle_timer  => {
                    return EditorEvent::IdleTimer
                }
            }
        }
    }

    pub async fn flush_writes(&mut self) -> anyhow::Result<()> {
        while self.saving.pending() {
            if let Some(save_event) = self.saving.next().await {
                let save_event = match save_event {
                    Ok(event) => event,
                    Err(err) => {
                        self.set_error(err.to_string());
                        bail!(err);
                    }
                };

                let doc = doc_mut!(self, &save_event.doc_id);
                doc.set_last_saved_revision(save_event.revision, save_event.save_time);
            }
        }

        Ok(())
    }
}
