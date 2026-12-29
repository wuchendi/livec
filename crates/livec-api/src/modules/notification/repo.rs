//! Channels and their deliveries.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json;
use uuid::Uuid;

use super::Event;
use crate::{
    modules::{
        account::User,
        audit::{Subject, record_by},
    },
    store::{Result, Store},
};

/// Deliveries on one page.
pub const PAGE: i64 = 20;
const KEEP_DAYS: i32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Kind {
    Webhook,
    Telegram,
    Browser,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Channel {
    pub id: Uuid,
    pub kind: Kind,
    /// Address of a webhook, or id of a Telegram chat. Empty for browsers.
    pub target: String,
    /// Key of a webhook, or token of a Telegram bot.
    pub secret: Option<String>,
    pub events: Json<Vec<Event>>,
    pub is_active: bool,
}

/// The result of sending an event through a channel.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Delivery {
    pub kind: Kind,
    pub target: String,
    pub event: String,
    pub text: String,
    pub at_ms: i64,
    pub duration_ms: i32,
    /// Missing without an answer, and for browsers.
    pub status_code: Option<i32>,
    /// Code of the reason when it failed.
    pub error: Option<String>,
}

/// A delivery in the list of all.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct StoredDelivery {
    pub id: i64,
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub delivery: Delivery,
}

impl Store {
    pub async fn channels(&self) -> Result<Vec<Channel>> {
        sqlx::query_as("SELECT id, kind, target, secret, events, is_active FROM notification_channels ORDER BY created_at, id")
            .fetch_all(&self.pool)
            .await
    }

    pub async fn channel(&self, id: Uuid) -> Result<Option<Channel>> {
        sqlx::query_as("SELECT id, kind, target, secret, events, is_active FROM notification_channels WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Adds a channel, or replaces the one with its id; only then is `is_new` false. The audit entry has no target,
    /// because the address of a webhook may hold a key.
    pub(super) async fn save_channel(&self, channel: &Channel, is_new: bool, by: &User) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO notification_channels (id, kind, target, secret, events, is_active) VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO UPDATE SET target = $3, secret = $4, events = $5, is_active = $6",
        )
        .bind(channel.id)
        .bind(channel.kind)
        .bind(&channel.target)
        .bind(&channel.secret)
        .bind(&channel.events)
        .bind(channel.is_active)
        .execute(&mut *tx)
        .await?;
        let action = if is_new { "notification.create" } else { "notification.update" };
        let detail = json!({ "channel": channel.kind, "is_active": channel.is_active });
        record_by(&mut tx, Some(by), action, Subject::detail(detail)).await?;
        tx.commit().await
    }

    pub(super) async fn delete_channel(&self, id: Uuid, by: &User) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let kind: Option<Kind> = sqlx::query_scalar("DELETE FROM notification_channels WHERE id = $1 RETURNING kind")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        if let Some(kind) = kind {
            record_by(&mut tx, Some(by), "notification.delete", Subject::detail(json!({ "channel": kind }))).await?;
        }
        tx.commit().await?;
        Ok(kind.is_some())
    }

    pub(super) async fn save_delivery(&self, delivery: &Delivery) -> Result<()> {
        sqlx::query(
            "INSERT INTO notification_deliveries (kind, target, event, text, duration_ms, status_code, error)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(delivery.kind)
        .bind(&delivery.target)
        .bind(&delivery.event)
        .bind(&delivery.text)
        .bind(delivery.duration_ms)
        .bind(delivery.status_code)
        .bind(&delivery.error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// One page of the deliveries of all channels, newest first, and the number of all of them.
    pub(super) async fn deliveries(&self, page: u32) -> Result<(Vec<StoredDelivery>, i64)> {
        let deliveries = sqlx::query_as(
            "SELECT id, kind, target, event, text, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms, duration_ms,
                 status_code, error
             FROM notification_deliveries ORDER BY id DESC LIMIT $1 OFFSET $2",
        )
        .bind(PAGE)
        .bind(i64::from(page.saturating_sub(1)) * PAGE)
        .fetch_all(&self.pool);
        let total = sqlx::query_scalar("SELECT count(*) FROM notification_deliveries").fetch_one(&self.pool);
        tokio::try_join!(deliveries, total)
    }

    pub async fn delete_old_deliveries(&self) -> Result<()> {
        sqlx::query("DELETE FROM notification_deliveries WHERE created_at < now() - make_interval(days => $1)")
            .bind(KEEP_DAYS)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
