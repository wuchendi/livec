//! Requests and seats of the guests in a co-host broadcast. A user has at most one of them at a time.

use uuid::Uuid;

use super::{Result, Store, Subject};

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
    /// Tells whether the request is new, because asking again changes nothing. Gives nothing when too many are waiting.
    pub async fn request_seat(&self, broadcast: Uuid, user: Uuid) -> Result<Option<bool>> {
        let (is_new, is_known): (bool, bool) = sqlx::query_as(
            "WITH added AS (
                 INSERT INTO stage_members (id, broadcast_id, user_id) SELECT $1, $2, $3
                 WHERE (SELECT count(*) FROM stage_members WHERE broadcast_id = $2 AND status = 'requested') < 50
                 ON CONFLICT DO NOTHING RETURNING id
             )
             SELECT EXISTS (SELECT 1 FROM added), EXISTS (
                 SELECT 1 FROM stage_members WHERE broadcast_id = $2 AND user_id = $3 AND status IN ('requested', 'accepted'))",
        )
        .bind(Uuid::new_v4())
        .bind(broadcast)
        .bind(user)
        .fetch_one(&self.pool)
        .await?;
        Ok((is_new || is_known).then_some(is_new))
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

    /// Gives the request or seat that the user had.
    pub async fn leave_stage(&self, broadcast: Uuid, user: Uuid) -> Result<Option<Uuid>> {
        sqlx::query_scalar(
            "UPDATE stage_members SET status = 'left'
             WHERE broadcast_id = $1 AND user_id = $2 AND status IN ('requested', 'accepted') RETURNING id",
        )
        .bind(broadcast)
        .bind(user)
        .fetch_optional(&self.pool)
        .await
    }

    /// Records who is on the given stages and returns everyone who holds a seat there. Guests absent for 60 s lose theirs.
    pub async fn update_seats(&self, broadcasts: &[Uuid], present: &[Uuid], restart_absence: bool) -> Result<Vec<Uuid>> {
        let checked: Vec<(Uuid, bool)> = sqlx::query_as(
            "UPDATE stage_members SET
                 status = CASE WHEN $3 OR id = ANY ($2) OR seen_at > now() - interval '60 seconds' THEN 'accepted' ELSE 'left' END,
                 seen_at = CASE WHEN $3 OR id = ANY ($2) THEN now() ELSE seen_at END
             WHERE broadcast_id = ANY ($1) AND status = 'accepted' RETURNING id, status = 'accepted'",
        )
        .bind(broadcasts)
        .bind(present)
        .bind(restart_absence)
        .fetch_all(&self.pool)
        .await?;
        for (absent, _) in checked.iter().filter(|(_, is_seated)| !is_seated) {
            self.audit(None, "stage.leave", Subject::guest(*absent)).await;
        }
        Ok(checked.into_iter().filter(|(_, is_seated)| *is_seated).map(|(id, _)| id).collect())
    }
}
