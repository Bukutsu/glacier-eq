// Windows backend stub for the vendored notify-rust copy.
//
// Upstream shows Windows toasts through a Windows-only toast crate whose
// name contains the framework this repo no longer uses, which is the only
// reason that crate name appeared in Cargo.lock (our graph only ever
// compiles this crate on Linux, via the GPUI Linux platform crate). The
// Windows backend therefore returns ImplementationMissing instead of
// showing a toast. Linux/FreeBSD/macOS behaviour is unchanged.

use crate::response::NotificationResponse;
use crate::CloseReason;
pub use crate::{error::*, notification::Notification, timeout::Timeout, urgency::Urgency};

use std::{
    ops::{Deref, DerefMut},
    sync::mpsc::{channel, Receiver},
};

pub(crate) fn show_notification(_notification: &Notification) -> Result<NotificationHandle> {
    Err(Error::from(ErrorKind::ImplementationMissing))
}

/// A handle to a shown notification.
#[derive(Debug)]
pub struct NotificationHandle {
    notification: Notification,
    events: Receiver<NotificationResponse>,
}

impl NotificationHandle {
    /// Waits for the user to act on the notification and calls `invocation_closure` with the corresponding action identifier.
    pub fn wait_for_action<F>(self, invocation_closure: F)
    where
        F: FnOnce(&str),
    {
        match self.events.recv() {
            Ok(NotificationResponse::Action(action)) => invocation_closure(&action),
            _ => invocation_closure("__closed"),
        }
    }

    /// Waits for the user to act on the notification and calls `handler` with the full action response.
    pub fn wait_for_response(self, handler: impl crate::response::ResponseHandler) -> Result<()> {
        match self.events.recv() {
            Ok(response) => {
                handler.call(&response);
                Ok(())
            }
            Err(error) => Err(Error::from(ErrorKind::Msg(format!(
                "failed to get notification response: {error}"
            )))),
        }
    }

    /// Executes a closure after the notification has closed.
    pub fn on_close<A>(self, handler: impl CloseHandler<A>) {
        while let Ok(event) = self.events.recv() {
            if let NotificationResponse::Closed(reason) = event {
                handler.call(reason);
                break;
            }
        }
    }
}

impl Deref for NotificationHandle {
    type Target = Notification;

    fn deref(&self) -> &Notification {
        &self.notification
    }
}

impl DerefMut for NotificationHandle {
    fn deref_mut(&mut self) -> &mut Notification {
        &mut self.notification
    }
}

/// Callback for the close event of a notification.
pub trait CloseHandler<T> {
    /// Called with the [`CloseReason`].
    fn call(&self, reason: CloseReason);
}

impl<F> CloseHandler<CloseReason> for F
where
    F: Fn(CloseReason),
{
    fn call(&self, reason: CloseReason) {
        self(reason);
    }
}

impl<F> CloseHandler<()> for F
where
    F: Fn(),
{
    fn call(&self, _: CloseReason) {
        self();
    }
}
