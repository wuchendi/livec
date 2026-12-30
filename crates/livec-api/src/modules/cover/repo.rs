//! Covers that hosts chose. The memory copy has only their versions.

use axum::body::Bytes;
use uuid::Uuid;

use crate::{
    modules::{
        account::User,
        audit::{Subject, record},
    },
    store::{Result, Store},
};

impl Store {
    /// Gives the version and the JPEG.
    pub(super) async fn cover(&self, room: Uuid) -> Result<Option<(Uuid, Bytes)>> {
        let cover: Option<(Uuid, Vec<u8>)> = sqlx::query_as("SELECT version, picture FROM room_covers WHERE room_id = $1")
            .bind(room)
            .fetch_optional(&self.pool)
            .await?;
        Ok(cover.map(|(version, jpeg)| (version, jpeg.into())))
    }

    /// Replaces the cover. Returns false when there is no such room.
    pub async fn set_cover(&self, room: Uuid, jpeg: &[u8], by: &User) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        // The lock keeps the room from being deleted before the cover is there to be deleted with it
        let done = sqlx::query(
            "INSERT INTO room_covers (room_id, version, picture)
             SELECT id, $2, $3 FROM rooms WHERE id = $1 AND deleted_at IS NULL FOR KEY SHARE
             ON CONFLICT (room_id) DO UPDATE SET version = excluded.version, picture = excluded.picture",
        )
        .bind(room)
        .bind(Uuid::new_v4())
        .bind(jpeg)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        record(&mut tx, Some(by), "room.cover", Subject::room(room)).await?;
        tx.commit().await?;
        self.after_change().await;
        Ok(true)
    }

    /// Does nothing without a cover.
    pub async fn remove_cover(&self, room: Uuid, by: &User) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query("DELETE FROM room_covers WHERE room_id = $1").bind(room).execute(&mut *tx).await?;
        if done.rows_affected() == 1 {
            record(&mut tx, Some(by), "room.uncover", Subject::room(room)).await?;
        }
        tx.commit().await?;
        self.after_change().await;
        Ok(())
    }
}
