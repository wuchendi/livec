//! What happens in the sessions of meetings. Every change first locks the row of the meeting, so the limits hold when
//! several come at once.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::json;
use sqlx::{PgConnection, Postgres, Transaction, types::Json};
use uuid::Uuid;

use super::repo::lock_meeting;
use crate::{
    error::ApiError,
    modules::{
        account::User,
        audit::{Subject, record},
    },
    servers::livekit::{Person as Connected, Stage, meeting_room},
    store::{Result, Store},
};

const MAX_PEOPLE: usize = 10;

type Checked<T> = std::result::Result<T, ApiError>;

/// A session that has not ended, with the people who are there.
#[derive(sqlx::FromRow)]
pub struct Session {
    pub id: Uuid,
    meeting_id: Uuid,
    creator_id: Option<Uuid>,
    pub host_id: Option<Uuid>,
    pub is_locked: bool,
    pub screen_id: Option<Uuid>,
    /// Nobody claimed the screen or shared it lately.
    is_screen_old: bool,
    /// Nobody was there for 5 min.
    is_expired: bool,
    /// Who came first is first.
    pub people: Json<Vec<Person>>,
}

#[derive(Deserialize)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    is_admin: bool,
    /// Without an account.
    pub is_guest: bool,
    pub joined_ms: i64,
    /// Not seen for 30 s.
    is_late: bool,
}

impl Session {
    pub fn person(&self, id: Uuid) -> Checked<&Person> {
        self.people.iter().find(|person| person.id == id).ok_or(ApiError::conflict("not_in_meeting"))
    }

    pub fn check_host(&self, user: &User) -> Checked<()> {
        if self.host_id == Some(user.id) { Ok(()) } else { Err(ApiError::FORBIDDEN) }
    }

    /// The host cannot remove the creator or an admin, so nobody takes over the meeting of somebody else.
    pub fn is_removable(&self, person: &Person) -> bool {
        !person.is_admin && ![self.creator_id, self.host_id].contains(&Some(person.id))
    }

    fn has(&self, user: Uuid) -> bool {
        self.people.iter().any(|person| person.id == user)
    }
}

/// Reads the open session of one meeting, or of all.
async fn open_sessions(db: &mut PgConnection, meeting: Option<Uuid>) -> Result<Vec<Session>> {
    sqlx::query_as(
        "SELECT s.id, s.meeting_id, m.creator_id, s.host_id, s.is_locked, s.screen_id,
             coalesce(s.screen_at < now() - interval '15 seconds', true) AS is_screen_old,
             coalesce(s.empty_at < now() - interval '5 minutes', false) AS is_expired,
             (SELECT coalesce(json_agg(json_build_object('id', u.id, 'name', u.username, 'is_admin', u.role = 'admin', 'is_guest', u.role = 'guest',
                  'joined_ms', (extract(epoch FROM y.joined_at) * 1000)::bigint,
                  'is_late', y.seen_at < now() - interval '30 seconds') ORDER BY y.joined_at, y.id), '[]')
              FROM meeting_stays y JOIN users u ON u.id = y.user_id
              WHERE y.session_id = s.id AND y.status = 'present') AS people
         FROM meeting_sessions s JOIN meetings m ON m.id = s.meeting_id
         WHERE s.ended_at IS NULL AND ($1 IS NULL OR s.meeting_id = $1)",
    )
    .bind(meeting)
    .fetch_all(db)
    .await
}

async fn open_session(db: &mut PgConnection, meeting: Uuid) -> Result<Option<Session>> {
    Ok(open_sessions(db, Some(meeting)).await?.pop())
}

/// The open session, for somebody who is there. Others learn why they are not.
async fn own_session(db: &mut PgConnection, meeting: Uuid, user: Uuid) -> Checked<Session> {
    if let Some(session) = open_session(db, meeting).await?.filter(|session| session.has(user)) {
        return Ok(session);
    }
    let latest: Option<(Option<String>, bool)> = sqlx::query_as(
        "SELECT y.status, coalesce(y.is_ended, false) FROM meetings m LEFT JOIN LATERAL (
             SELECT y.status, s.ended_at IS NOT NULL AS is_ended
             FROM meeting_stays y JOIN meeting_sessions s ON s.id = y.session_id
             WHERE s.meeting_id = m.id AND y.user_id = $2 ORDER BY y.joined_at DESC LIMIT 1) y ON true
         WHERE m.id = $1 AND m.deleted_at IS NULL",
    )
    .bind(meeting)
    .bind(user)
    .fetch_optional(db)
    .await?;
    Err(match latest {
        None => ApiError::NO_MEETING,
        Some((Some(status), _)) if status == "removed" => ApiError::conflict("meeting_removed"),
        Some((_, true)) => ApiError::conflict("meeting_ended"),
        Some(_) => ApiError::conflict("not_in_meeting"),
    })
}

/// Whose stays end.
enum Who<'a> {
    All,
    One(Uuid),
    /// Those of them who were not seen for 30 s.
    Late(&'a [Uuid]),
}

/// Ends stays, each with its entry in the audit log. `settle` or the end of the session has to follow.
async fn end_stays(tx: &mut PgConnection, session: &Session, who: Who<'_>, is_removal: bool, by: Option<&User>) -> Result<()> {
    let (users, only_late) = match who {
        Who::All => (None, false),
        Who::One(user) => (Some(vec![user]), false),
        Who::Late(users) => (Some(users.to_vec()), true),
    };
    let (status, action) = if is_removal { ("removed", "meeting.remove") } else { ("left", "meeting.leave") };
    let ended: Vec<(Uuid, String)> = sqlx::query_as(
        "UPDATE meeting_stays y SET status = $2 FROM users u
         WHERE u.id = y.user_id AND y.session_id = $1 AND y.status = 'present' AND ($3 IS NULL OR y.user_id = ANY ($3))
             AND (NOT $4 OR y.seen_at < now() - interval '30 seconds')
         RETURNING u.id, u.username",
    )
    .bind(session.id)
    .bind(status)
    .bind(users)
    .bind(only_late)
    .fetch_all(&mut *tx)
    .await?;
    for (id, name) in ended {
        let subject = Subject::meeting(session.meeting_id);
        let is_own = by.is_some_and(|by| by.id == id);
        let subject = if is_own { subject } else { subject.with(json!({ "user": name })) };
        record(&mut *tx, by, action, subject).await?;
    }
    Ok(())
}

/// Brings the open session in line with its stays after a change of them: who is host, whether it is empty, and that only
/// somebody who is there has the screen. `arrived` started a new stay.
async fn settle(tx: &mut PgConnection, meeting: Uuid, arrived: Option<Uuid>) -> Result<Option<Session>> {
    let Some(mut session) = open_session(tx, meeting).await? else { return Ok(None) };
    let creator = arrived.filter(|user| session.creator_id == Some(*user));
    let kept = session.host_id.filter(|host| session.has(*host));
    let first = session.people.iter().find(|person| !person.is_guest).or(session.people.first());
    let host = creator.or(kept).or(first.map(|person| person.id));
    let new_host =
        session.people.iter().find(|person| host == Some(person.id) && session.host_id.is_some_and(|old| old != person.id));
    if let Some(person) = new_host {
        let subject = Subject::meeting(meeting).with(json!({ "user": person.name }));
        record(&mut *tx, None, "meeting.hand_over", subject).await?;
    }
    session.screen_id = session.screen_id.filter(|user| session.has(*user));
    (session.host_id, session.is_locked) = (host, session.is_locked && host.is_some());
    sqlx::query(
        "UPDATE meeting_sessions SET host_id = $2, is_locked = $3, screen_id = $4,
             empty_at = CASE WHEN $2 IS NULL THEN coalesce(empty_at, now()) END
         WHERE id = $1",
    )
    .bind(session.id)
    .bind(session.host_id)
    .bind(session.is_locked)
    .bind(session.screen_id)
    .execute(tx)
    .await?;
    Ok(Some(session))
}

/// Ends the session for everybody. The caller has locked the meeting.
pub(super) async fn end_open_session(tx: &mut PgConnection, meeting: Uuid, by: Option<&User>) -> Result<()> {
    let Some(session) = open_session(tx, meeting).await? else { return Ok(()) };
    end_stays(tx, &session, Who::All, false, by).await?;
    sqlx::query(
        "UPDATE meeting_sessions SET ended_at = now(), host_id = NULL, is_locked = false, screen_id = NULL WHERE id = $1",
    )
    .bind(session.id)
    .execute(&mut *tx)
    .await?;
    record(tx, by, "meeting.end", Subject::meeting(meeting)).await
}

/// Ends the stays of a user who is banned or about to be deleted. New ones wait for the end of the transaction.
pub(crate) async fn take_stays(tx: &mut PgConnection, user: Uuid, by: Option<&User>) -> Result<()> {
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE").bind(user).execute(&mut *tx).await?;
    // Deleting the user also changes the created meetings. Everybody locks several meetings in the same order
    let meetings: Vec<(Uuid, bool)> = sqlx::query_as(
        "WITH stays AS (
             SELECT s.meeting_id FROM meeting_stays y JOIN meeting_sessions s ON s.id = y.session_id
             WHERE y.user_id = $1 AND y.status = 'present'
         )
         SELECT id, id IN (SELECT meeting_id FROM stays) FROM meetings
         WHERE creator_id = $1 OR id IN (SELECT meeting_id FROM stays) ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(user)
    .fetch_all(&mut *tx)
    .await?;
    for (meeting, _) in meetings.into_iter().filter(|(_, is_there)| *is_there) {
        if let Some(session) = open_session(tx, meeting).await? {
            end_stays(tx, &session, Who::One(user), false, by).await?;
            settle(tx, meeting, None).await?;
        }
    }
    Ok(())
}

impl Store {
    /// Commits what may end stays, and tells the open chats. An error may come after the change was stored, so they check
    /// then too.
    pub(super) async fn commit_stays(&self, tx: Transaction<'_, Postgres>) -> Result<()> {
        let result = tx.commit().await;
        self.stays_changed();
        result
    }

    pub(crate) async fn is_in_session(&self, session: Uuid, user: Uuid) -> Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM meeting_stays WHERE session_id = $1 AND user_id = $2 AND status = 'present')",
        )
        .bind(session)
        .bind(user)
        .fetch_one(&self.pool)
        .await
    }

    /// Starts a stay, and a session when there is none. Who is there already keeps the stay, whatever the rules say now.
    /// `has_pass` tells whether the user knew the password with a hash.
    pub(super) async fn join_meeting(&self, id: Uuid, user: &User, has_pass: impl Fn(&str) -> bool) -> Checked<Session> {
        let mut tx = self.pool.begin().await?;
        // A ban that runs at the same time either waits for the new stay or is seen here
        let sql = "SELECT id, username, role FROM users WHERE id = $1 AND banned_at IS NULL FOR SHARE";
        let user: Option<User> = sqlx::query_as(sql).bind(user.id).fetch_optional(&mut *tx).await?;
        let user = user.ok_or(ApiError::SIGNED_OUT)?;
        let meeting = lock_meeting(&mut tx, id).await?;
        let open = open_session(&mut tx, id).await?;
        if let Some(session) = open.as_ref().filter(|session| session.has(user.id)) {
            sqlx::query("UPDATE meeting_stays SET seen_at = now() WHERE session_id = $1 AND user_id = $2 AND status = 'present'")
                .bind(session.id)
                .bind(user.id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return open.ok_or(ApiError::INTERNAL);
        }
        if !meeting.admits(&user, has_pass) {
            return Err(ApiError::MEETING_PASSWORD);
        }
        let session = match &open {
            Some(session) => {
                let sql = "SELECT EXISTS (
                     SELECT 1 FROM meeting_stays WHERE session_id = $1 AND user_id = $2 AND status = 'removed')";
                if sqlx::query_scalar(sql).bind(session.id).bind(user.id).fetch_one(&mut *tx).await? {
                    return Err(ApiError::conflict("meeting_removed"));
                }
                if session.is_locked && meeting.creator_id != Some(user.id) {
                    return Err(ApiError::conflict("meeting_locked"));
                }
                if session.people.len() >= MAX_PEOPLE {
                    return Err(ApiError::conflict("meeting_full"));
                }
                session.id
            }
            None => {
                let sql = "WITH chat AS (INSERT INTO chats (id) VALUES ($1))
                     INSERT INTO meeting_sessions (id, meeting_id) VALUES ($1, $2) RETURNING id";
                sqlx::query_scalar(sql).bind(Uuid::new_v4()).bind(id).fetch_one(&mut *tx).await?
            }
        };
        // The transaction may have waited, and the order of joining decides who becomes host
        sqlx::query(
            "INSERT INTO meeting_stays (id, session_id, user_id, joined_at, seen_at)
             VALUES ($1, $2, $3, clock_timestamp(), clock_timestamp())",
        )
        .bind(Uuid::new_v4())
        .bind(session)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
        record(&mut tx, Some(&user), "meeting.join", Subject::meeting(id)).await?;
        let session = settle(&mut tx, id, Some(user.id)).await?;
        tx.commit().await?;
        session.ok_or(ApiError::INTERNAL)
    }

    pub(super) async fn leave_meeting(&self, id: Uuid, user: &User) -> Checked<()> {
        let mut tx = self.pool.begin().await?;
        match lock_meeting(&mut tx, id).await {
            // The end of the meeting has ended the stay
            Err(ApiError::Refused(..)) => return Ok(()),
            locked => locked?,
        };
        if let Some(session) = open_session(&mut tx, id).await?.filter(|session| session.has(user.id)) {
            end_stays(&mut tx, &session, Who::One(user.id), false, Some(user)).await?;
            settle(&mut tx, id, None).await?;
        }
        self.commit_stays(tx).await?;
        Ok(())
    }

    pub(crate) async fn meeting_session(&self, id: Uuid, user: &User) -> Checked<Session> {
        own_session(&mut *self.pool.acquire().await?, id, user.id).await
    }

    pub(super) async fn change_session(&self, id: Uuid, by: &User, lock: Option<bool>, host: Option<Uuid>) -> Checked<()> {
        let mut tx = self.pool.begin().await?;
        lock_meeting(&mut tx, id).await?;
        let session = own_session(&mut tx, id, by.id).await?;
        session.check_host(by)?;
        let host = host.map(|host| session.person(host)).transpose()?;
        sqlx::query(
            "UPDATE meeting_sessions SET is_locked = coalesce($2, is_locked), host_id = coalesce($3, host_id) WHERE id = $1",
        )
        .bind(session.id)
        .bind(lock)
        .bind(host.map(|person| person.id))
        .execute(&mut *tx)
        .await?;
        if let Some(is_locked) = lock.filter(|lock| *lock != session.is_locked) {
            let action = if is_locked { "meeting.lock" } else { "meeting.unlock" };
            record(&mut tx, Some(by), action, Subject::meeting(id)).await?;
        }
        if let Some(person) = host.filter(|person| person.id != by.id) {
            let subject = Subject::meeting(id).with(json!({ "user": person.name }));
            record(&mut tx, Some(by), "meeting.hand_over", subject).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Ends the session for everybody, on behalf of the host.
    pub(super) async fn end_session(&self, id: Uuid, by: &User) -> Checked<()> {
        let mut tx = self.pool.begin().await?;
        lock_meeting(&mut tx, id).await?;
        own_session(&mut tx, id, by.id).await?.check_host(by)?;
        end_open_session(&mut tx, id, Some(by)).await?;
        self.commit_stays(tx).await?;
        Ok(())
    }

    /// The person cannot return to this session.
    pub(super) async fn remove_from_meeting(&self, id: Uuid, by: &User, person: Uuid) -> Checked<()> {
        let mut tx = self.pool.begin().await?;
        lock_meeting(&mut tx, id).await?;
        let session = own_session(&mut tx, id, by.id).await?;
        session.check_host(by)?;
        if !session.is_removable(session.person(person)?) {
            return Err(ApiError::conflict("cannot_remove"));
        }
        end_stays(&mut tx, &session, Who::One(person), true, Some(by)).await?;
        settle(&mut tx, id, None).await?;
        self.commit_stays(tx).await?;
        Ok(())
    }

    /// Reserves the screen for the user and gives the session. One person at a time has it.
    pub(super) async fn claim_screen(&self, id: Uuid, user: &User) -> Checked<Uuid> {
        let mut tx = self.pool.begin().await?;
        lock_meeting(&mut tx, id).await?;
        let session = own_session(&mut tx, id, user.id).await?;
        if session.screen_id.is_some_and(|holder| holder != user.id) {
            return Err(ApiError::conflict("screen_taken"));
        }
        sqlx::query("UPDATE meeting_sessions SET screen_id = $2, screen_at = now() WHERE id = $1")
            .bind(session.id)
            .bind(user.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(session.id)
    }

    /// Gives the session when the user had the screen.
    pub(super) async fn release_screen(&self, id: Uuid, user: &User) -> Checked<Option<Uuid>> {
        let mut tx = self.pool.begin().await?;
        lock_meeting(&mut tx, id).await?;
        let session = sqlx::query_scalar(
            "UPDATE meeting_sessions SET screen_id = NULL
             WHERE meeting_id = $1 AND screen_id = $2 AND ended_at IS NULL RETURNING id",
        )
        .bind(id)
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(session)
    }

    /// Records who is connected and who shares the screen, or starts all waiting again. What somebody else is changing is
    /// skipped, because waiting for several rows could end in a deadlock.
    async fn mark_seen(&self, seen: &[(Uuid, Uuid)], sharing: &[Uuid], restart: bool) -> Result<()> {
        let (sessions, users): (Vec<_>, Vec<_>) = seen.iter().copied().unzip();
        sqlx::query(
            "UPDATE meeting_stays SET seen_at = now() WHERE id IN (
                 SELECT y.id FROM meeting_stays y JOIN meeting_sessions s ON s.id = y.session_id
                 WHERE s.ended_at IS NULL AND y.status = 'present'
                     AND ($3 OR (y.session_id, y.user_id) IN (SELECT * FROM unnest($1::uuid[], $2::uuid[])))
                 FOR UPDATE OF y SKIP LOCKED)",
        )
        .bind(sessions)
        .bind(users)
        .bind(restart)
        .execute(&self.pool)
        .await?;
        if restart || !sharing.is_empty() {
            sqlx::query(
                "UPDATE meeting_sessions SET screen_at = now(), empty_at = CASE WHEN $2 AND empty_at IS NOT NULL THEN now() ELSE empty_at END
                 WHERE id IN (SELECT id FROM meeting_sessions WHERE ended_at IS NULL AND ($2 OR id = ANY ($1)) FOR UPDATE SKIP LOCKED)",
            )
            .bind(sharing)
            .bind(restart)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// Ends what has waited too long, and gives the session unless it is over. The rules are applied again with the lock.
    async fn expire(&self, meeting: Uuid, absent: &[Uuid], unshared: Option<Uuid>) -> Checked<Option<Session>> {
        let mut tx = self.pool.begin().await?;
        lock_meeting(&mut tx, meeting).await?;
        let Some(session) = open_session(&mut tx, meeting).await? else { return Ok(None) };
        end_stays(&mut tx, &session, Who::Late(absent), false, None).await?;
        if unshared.is_some() && session.screen_id == unshared && session.is_screen_old {
            sqlx::query("UPDATE meeting_sessions SET screen_id = NULL WHERE id = $1").bind(session.id).execute(&mut *tx).await?;
        }
        let mut session = settle(&mut tx, meeting, None).await?;
        if session.as_ref().is_some_and(|session| session.people.is_empty() && session.is_expired) {
            end_open_session(&mut tx, meeting, None).await?;
            session = None;
        }
        self.commit_stays(tx).await?;
        Ok(session)
    }
}

/// Compares the sessions with the rooms of the meetings in the stage server, and repairs both. `rooms` was read before, so
/// whoever is in there without a stay has lost it. With `restart` nobody had a chance to be seen, so nobody is late.
pub(crate) async fn check(
    store: &Store,
    stage: &impl Stage,
    rooms: &HashMap<String, Vec<Connected>>,
    restart: bool,
) -> Result<()> {
    let sessions = open_sessions(&mut *store.pool.acquire().await?, None).await?;
    let nobody = vec![];
    let connected = |session: &Session| rooms.get(&meeting_room(session.id)).unwrap_or(&nobody);
    let shares = |session: &Session| {
        let sharing = connected(session).iter().find(|person| person.shares_screen && session.screen_id == id_of(person));
        sharing.is_some()
    };
    if !sessions.is_empty() {
        let seen: Vec<(Uuid, Uuid)> =
            sessions.iter().flat_map(|s| connected(s).iter().filter_map(id_of).map(|user| (s.id, user))).collect();
        let sharing: Vec<Uuid> = sessions.iter().filter(|session| shares(session)).map(|session| session.id).collect();
        store.mark_seen(&seen, &sharing, restart).await?;
    }

    let mut open = HashMap::new();
    for session in sessions {
        let seen: HashSet<Uuid> = connected(&session).iter().filter_map(id_of).collect();
        let late = session.people.iter().filter(|person| person.is_late && !seen.contains(&person.id));
        let absent: Vec<Uuid> = late.map(|person| person.id).collect();
        let unshared = session.screen_id.filter(|_| session.is_screen_old && !shares(&session));
        let is_over = !restart && (session.is_expired || !absent.is_empty() || unshared.is_some());
        let session = if is_over {
            match store.expire(session.meeting_id, &absent, unshared).await {
                Ok(session) => session,
                Err(ApiError::Database(error)) => return Err(error),
                // Deleted since then
                Err(_) => None,
            }
        } else {
            Some(session)
        };
        if let Some(session) = session {
            open.insert(meeting_room(session.id), session);
        }
    }

    for (room, people) in rooms {
        let Some(session) = open.get(room) else {
            if let Err(error) = stage.close(room).await {
                tracing::warn!(%error, "closing a meeting failed, will retry");
            }
            continue;
        };
        for person in people {
            let id = id_of(person);
            let result = if !id.is_some_and(|id| session.has(id)) {
                stage.remove(room, &person.identity).await
            } else if person.may_share != (session.screen_id == id) {
                stage.allow_screen(room, &person.identity, !person.may_share).await
            } else {
                continue;
            };
            if let Err(error) = result {
                tracing::warn!(%error, "correcting a person in a meeting failed, will retry");
            }
        }
    }
    Ok(())
}

fn id_of(person: &Connected) -> Option<Uuid> {
    person.identity.parse().ok()
}
