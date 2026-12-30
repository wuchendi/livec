//! Requests and seats of the guests in a co-host broadcast. A user has at most one of them at a time.

use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    modules::{
        account::User,
        audit::{Subject, record, record_by},
        room::{Holder, load_rooms},
    },
    store::{Result, Store},
};

/// Guests next to the streamer.
const GUEST_SEATS: i64 = 3;

#[derive(Debug, sqlx::FromRow)]
pub struct Member {
    pub id: Uuid,
    pub name: String,
    pub status: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Accepted {
    Yes,
    StageFull,
    NoSuchRequest,
}

/// A request or seat in an active broadcast.
#[derive(sqlx::FromRow)]
struct Seat {
    member: Uuid,
    room: Uuid,
    #[sqlx(flatten)]
    user: User,
}

/// Takes requests and seats from those whom the rule of the room refuses now, in one room or of one user. A seat does not
/// tell which password its holder knew, so with a password only those who manage the room stay.
pub(crate) async fn take_seats(tx: &mut PgConnection, room: Option<Uuid>, user: Option<Uuid>) -> Result<()> {
    let seats: Vec<Seat> = sqlx::query_as(
        "SELECT m.id AS member, b.room_id AS room, u.id, u.username, u.role FROM stage_members m
         JOIN broadcasts b ON b.id = m.broadcast_id JOIN users u ON u.id = m.user_id
         WHERE b.status <> 'ended' AND m.status IN ('requested', 'accepted')
             AND ($1 IS NULL OR b.room_id = $1) AND ($2 IS NULL OR m.user_id = $2)",
    )
    .bind(room)
    .bind(user)
    .fetch_all(&mut *tx)
    .await?;
    let ids: Vec<Uuid> = seats.iter().map(|seat| seat.room).collect();
    let rooms = load_rooms(&mut *tx, Some(&ids)).await?;
    let is_admitted = |seat: &Seat| {
        let holder = Holder { user: Some(seat.user.id), entry: None };
        rooms.iter().any(|room| room.id == seat.room && room.admit(&holder, Some(&seat.user)).is_ok())
    };
    let lost: Vec<Uuid> = seats.iter().filter(|seat| !is_admitted(seat)).map(|seat| seat.member).collect();
    sqlx::query("UPDATE stage_members SET status = 'removed' WHERE id = ANY ($1) AND status IN ('requested', 'accepted')")
        .bind(lost)
        .execute(tx)
        .await?;
    Ok(())
}

impl Store {
    /// Tells whether the request is new, because asking again changes nothing. Gives nothing when too many are waiting.
    pub async fn request_seat(&self, broadcast: Uuid, user: Uuid, by: Option<&User>) -> Result<Option<bool>> {
        let mut tx = self.pool.begin().await?;
        let room: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO stage_members (id, broadcast_id, user_id) SELECT $1, $2, $3
             WHERE (SELECT count(*) FROM stage_members WHERE broadcast_id = $2 AND status = 'requested') < 50
             ON CONFLICT DO NOTHING RETURNING (SELECT room_id FROM broadcasts WHERE id = $2)",
        )
        .bind(Uuid::new_v4())
        .bind(broadcast)
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(room) = room {
            record_by(&mut tx, by, "stage.request", Subject::room(room)).await?;
            tx.commit().await?;
            return Ok(Some(true));
        }
        // A statement of its own also sees a request that the one above waited for
        let is_known: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM stage_members WHERE broadcast_id = $1 AND user_id = $2 AND status IN ('requested', 'accepted'))",
        )
        .bind(broadcast)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
        Ok(is_known.then_some(false))
    }

    /// The latest request of a user.
    pub async fn seat(&self, broadcast: Uuid, user: Uuid) -> Result<Option<Member>> {
        sqlx::query_as(
            "SELECT m.id, u.username AS name, m.status FROM stage_members m JOIN users u ON u.id = m.user_id
             WHERE m.broadcast_id = $1 AND m.user_id = $2 ORDER BY m.created_at DESC LIMIT 1",
        )
        .bind(broadcast)
        .bind(user)
        .fetch_optional(&self.pool)
        .await
    }

    /// Lists waiting requests and guests on stage.
    pub async fn members(&self, broadcast: Uuid) -> Result<Vec<Member>> {
        sqlx::query_as(
            "SELECT m.id, u.username AS name, m.status FROM stage_members m JOIN users u ON u.id = m.user_id
             WHERE m.broadcast_id = $1 AND m.status IN ('requested', 'accepted') ORDER BY m.created_at",
        )
        .bind(broadcast)
        .fetch_all(&self.pool)
        .await
    }

    pub async fn accept_member(&self, broadcast: Uuid, member: Uuid, by: Option<&User>) -> Result<Accepted> {
        let mut tx = self.pool.begin().await?;
        // Locking the broadcast makes concurrent decisions wait for each other
        sqlx::query("SELECT 1 FROM broadcasts WHERE id = $1 FOR UPDATE").bind(broadcast).execute(&mut *tx).await?;
        let seated: i64 =
            sqlx::query_scalar("SELECT count(*) FROM stage_members WHERE broadcast_id = $1 AND status = 'accepted'")
                .bind(broadcast)
                .fetch_one(&mut *tx)
                .await?;
        if seated >= GUEST_SEATS {
            return Ok(Accepted::StageFull);
        }
        let done = sqlx::query(
            "UPDATE stage_members SET status = 'accepted', seen_at = now() WHERE id = $1 AND broadcast_id = $2 AND status = 'requested'",
        )
        .bind(member)
        .bind(broadcast)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Ok(Accepted::NoSuchRequest);
        }
        record_by(&mut tx, by, "stage.accept", Subject::guest(member)).await?;
        tx.commit().await?;
        Ok(Accepted::Yes)
    }

    /// Rejects a waiting request or takes a guest off the stage.
    pub async fn dismiss_member(&self, broadcast: Uuid, member: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query(
            "UPDATE stage_members SET status = CASE WHEN status = 'requested' THEN 'rejected' ELSE 'removed' END
             WHERE id = $1 AND broadcast_id = $2 AND status IN ('requested', 'accepted')",
        )
        .bind(member)
        .bind(broadcast)
        .execute(&mut *tx)
        .await?;
        let is_dismissed = done.rows_affected() == 1;
        if is_dismissed {
            record_by(&mut tx, by, "stage.dismiss", Subject::guest(member)).await?;
        }
        tx.commit().await?;
        Ok(is_dismissed)
    }

    /// Tells whether the user had a request or seat.
    pub async fn leave_stage(&self, broadcast: Uuid, user: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let member: Option<Uuid> = sqlx::query_scalar(
            "UPDATE stage_members SET status = 'left'
             WHERE broadcast_id = $1 AND user_id = $2 AND status IN ('requested', 'accepted') RETURNING id",
        )
        .bind(broadcast)
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(member) = member {
            record_by(&mut tx, by, "stage.leave", Subject::guest(member)).await?;
        }
        tx.commit().await?;
        Ok(member.is_some())
    }

    /// Records who is on the given stages and returns everyone who holds a seat there. Guests absent for 60 s lose theirs.
    pub async fn update_seats(&self, broadcasts: &[Uuid], present: &[Uuid], restart_absence: bool) -> Result<Vec<Uuid>> {
        let mut tx = self.pool.begin().await?;
        let checked: Vec<(Uuid, bool)> = sqlx::query_as(
            "UPDATE stage_members SET
                 status = CASE WHEN $3 OR id = ANY ($2) OR seen_at > now() - interval '60 seconds' THEN 'accepted' ELSE 'left' END,
                 seen_at = CASE WHEN $3 OR id = ANY ($2) THEN now() ELSE seen_at END
             WHERE broadcast_id = ANY ($1) AND status = 'accepted' RETURNING id, status = 'accepted'",
        )
        .bind(broadcasts)
        .bind(present)
        .bind(restart_absence)
        .fetch_all(&mut *tx)
        .await?;
        for (absent, _) in checked.iter().filter(|(_, is_seated)| !is_seated) {
            record(&mut tx, None, "stage.leave", Subject::guest(*absent)).await?;
        }
        tx.commit().await?;
        Ok(checked.into_iter().filter(|(_, is_seated)| *is_seated).map(|(id, _)| id).collect())
    }
}
