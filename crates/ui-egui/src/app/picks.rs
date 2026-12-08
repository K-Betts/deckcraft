//! Pickers that answer a maths edition feature: the request goes to the window's file service (which
//! shows the dialog off the UI pass) and the work waiting for the answer runs on a later pass.
//! Opening files for a command goes through `app/files.rs` instead.

use craft::host::{PickId, PickRequest, Picked};

use crate::SlideApp;

/// What to do with a picker's answer.
pub(crate) type PickDone = Box<dyn FnOnce(&mut SlideApp, Picked)>;

impl SlideApp {
    /// Shows a picker and runs `then` with its answer.
    pub(crate) fn pick_then(&mut self, request: PickRequest, then: impl FnOnce(&mut SlideApp, Picked) + 'static) {
        let ticket = self.host.files().pick(request);
        self.picks.push((ticket, Box::new(then)));
    }

    /// Saves `bytes` where the user chooses (a download in the browser), then runs `then`.
    pub(crate) fn save_then(&mut self, request: PickRequest, bytes: Vec<u8>, then: impl FnOnce(&mut SlideApp, Picked) + 'static) {
        let ticket = self.host.files().save(request, bytes);
        self.picks.push((ticket, Box::new(then)));
    }

    /// Runs the work of every picker that has answered.
    pub(crate) fn take_pick_answers(&mut self) {
        let tickets: Vec<PickId> = self.picks.iter().map(|(ticket, _)| *ticket).collect();
        for ticket in tickets {
            let Some(picked) = self.host.files().take_answer(ticket) else { continue };
            let Some(at) = self.picks.iter().position(|(t, _)| *t == ticket) else { continue };
            let (_, then) = self.picks.remove(at);
            then(self, picked);
        }
    }
}
