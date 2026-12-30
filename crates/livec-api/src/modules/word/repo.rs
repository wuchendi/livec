//! The stored list of blocked words.

use std::collections::BTreeSet;

use serde_json::json;
use sqlx::PgExecutor;

use super::BlockedWords;
use crate::{
    modules::{
        account::User,
        audit::{Subject, record_by},
    },
    store::{Result, Store},
};

pub(crate) async fn load_words(db: impl PgExecutor<'_>) -> Result<Vec<String>> {
    sqlx::query_scalar("SELECT word FROM blocked_words ORDER BY word").fetch_all(db).await
}

impl Store {
    /// Replaces the list, which applies as soon as this returns.
    pub(super) async fn replace_words(&self, words: &BTreeSet<String>, by: &User) -> Result<()> {
        let mut memory = self.words().write().await;
        let mut tx = self.pool.begin().await?;
        let old = BTreeSet::from_iter(load_words(&mut *tx).await?);
        let added: Vec<&String> = words.difference(&old).collect();
        let removed: Vec<&String> = old.difference(words).collect();
        if !added.is_empty() || !removed.is_empty() {
            sqlx::query("DELETE FROM blocked_words WHERE word = ANY ($1)").bind(&removed).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO blocked_words SELECT unnest($1::text[])").bind(&added).execute(&mut *tx).await?;
            let detail = json!({ "added": added, "removed": removed });
            record_by(&mut tx, Some(by), "word.update", Subject::detail(detail)).await?;
        }
        tx.commit().await?;
        *memory = BlockedWords::new(words);
        Ok(())
    }
}
