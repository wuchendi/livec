//! Requests and seats of the guests in a co-host broadcast. A user has at most one of them at a time.

use uuid::Uuid;

use super::{Result, Store};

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

impl Store {
    /// Returns false when too many requests are waiting. Asking again changes nothing.
    pub async fn request_seat(&self, broadcast: Uuid, user: Uuid) -> Result<bool> {
        sqlx::query_scalar(
            "WITH added AS (
                 INSERT INTO stage_members (id, broadcast_id, user_id) SELECT $1, $2, $3
                 WHERE (SELECT count(*) FROM stage_members WHERE broadcast_id = $2 AND status = 'requested') < 50
                 ON CONFLICT DO NOTHING RETURNING id
             )
             SELECT EXISTS (SELECT 1 FROM added) OR EXISTS (
                 SELECT 1 FROM stage_members WHERE broadcast_id = $2 AND user_id = $3 AND status IN ('requested', 'accepted'))",
        )
        .bind(Uuid::new_v4())
        .bind(broadcast)
        .bind(user)
        .fetch_one(&self.pool)
        .await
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

    pub async fn accept_member(&self, broadcast: Uuid, member: Uuid) -> Result<Accepted> {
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
        tx.commit().await?;
        Ok(if done.rows_affected() == 1 { Accepted::Yes } else { Accepted::NoSuchRequest })
    }

    /// Rejects a waiting request or takes a guest off the stage.
    pub async fn dismiss_member(&self, broadcast: Uuid, member: Uuid) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE stage_members SET status = CASE WHEN status = 'requested' THEN 'rejected' ELSE 'removed' END
             WHERE id = $1 AND broadcast_id = $2 AND status IN ('requested', 'accepted')",
        )
        .bind(member)
        .bind(broadcast)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn leave_stage(&self, broadcast: Uuid, user: Uuid) -> Result<()> {
        sqlx::query(
            "UPDATE stage_members SET status = 'left'
             WHERE broadcast_id = $1 AND user_id = $2 AND status IN ('requested', 'accepted')",
        )
        .bind(broadcast)
        .bind(user)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Records who is on the given stages and returns everyone who holds a seat there. Guests absent for 60 s lose theirs.
    pub async fn update_seats(&self, broadcasts: &[Uuid], present: &[Uuid], restart_absence: bool) -> Result<Vec<Uuid>> {
        sqlx::query_scalar(
            "WITH checked AS (
                 UPDATE stage_members SET
                     status = CASE WHEN $3 OR id = ANY ($2) OR seen_at > now() - interval '60 seconds' THEN 'accepted' ELSE 'left' END,
                     seen_at = CASE WHEN $3 OR id = ANY ($2) THEN now() ELSE seen_at END
                 WHERE broadcast_id = ANY ($1) AND status = 'accepted' RETURNING id, status
             )
             SELECT id FROM checked WHERE status = 'accepted'",
        )
        .bind(broadcasts)
        .bind(present)
        .bind(restart_absence)
        .fetch_all(&self.pool)
        .await
    }
}
