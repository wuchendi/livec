//! What one open page gets.

use std::future::pending;

use tokio::sync::{broadcast::Receiver, watch};
use uuid::Uuid;

use super::{Event, Notice};
use crate::{
    app::App,
    modules::account::{Role, User},
    store::Store,
};

pub(super) struct Browser {
    user: User,
    store: Store,
    /// Every event, of which the user gets the reminders of own rooms.
    events: Receiver<Notice>,
    /// What browser channels send, for admins.
    channels: Option<Receiver<Notice>>,
    access: watch::Receiver<()>,
    /// Room and time of the last reminder from a channel, because each channel sends it again.
    reminder: Option<(Uuid, u64)>,
}

impl Browser {
    pub fn new(app: &App, user: User) -> Self {
        let mut access = app.store.access_changes();
        // The role may have changed since the request was checked
        access.mark_changed();
        let channels = (user.role == Role::Admin).then(|| app.sender.browsers.subscribe());
        Self { user, store: app.store.clone(), events: app.store.notices(), channels, access, reminder: None }
    }

    /// Gives nothing when the page has to connect again: its user has another role or is gone, or it was too slow.
    pub async fn next(&mut self) -> Option<Notice> {
        loop {
            let from_channels = async {
                match &mut self.channels {
                    Some(channels) => channels.recv().await,
                    None => pending().await,
                }
            };
            tokio::select! {
                biased;
                _ = self.access.changed() => {
                    let users = self.store.users_by_id(&[self.user.id]).await.ok()?;
                    if users.get(&self.user.id)?.role != self.user.role {
                        return None;
                    }
                }
                notice = self.events.recv() => {
                    let notice = notice.ok()?;
                    if is_own_reminder(&self.user, &notice) {
                        return Some(notice);
                    }
                }
                notice = from_channels => {
                    let notice = notice.ok()?;
                    let room = notice.room.as_ref().filter(|_| notice.event == Event::Remind);
                    let reminder = room.map(|room| (room.id, notice.at_ms));
                    let is_repeated = reminder.is_some() && reminder == self.reminder;
                    self.reminder = reminder.or(self.reminder);
                    if !is_repeated && !is_own_reminder(&self.user, &notice) {
                        return Some(notice);
                    }
                }
            }
        }
    }
}

fn is_own_reminder(user: &User, notice: &Notice) -> bool {
    notice.event == Event::Remind && notice.room.as_ref().is_some_and(|room| room.owner_id == Some(user.id))
}
