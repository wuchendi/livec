//! The configuration of Alertmanager. It sends alerts to the service, except the one that the service is down, which goes
//! directly to the channels.

use std::{path::PathBuf, time::Duration};

use serde_json::{Value, json};
use tokio::{
    fs::{self, OpenOptions},
    io::{self, AsyncWriteExt},
    sync::Mutex,
};

use super::{
    Event,
    repo::{Channel, Kind},
};
use crate::store::Store;

const FILE: &str = "alertmanager.json";

pub struct Alertmanager {
    /// Shared with Alertmanager.
    pub directory: PathBuf,
    /// Such as `http://alertmanager:9093`.
    pub url: String,
    /// Where the service takes alerts, with the secret.
    pub callback: String,
    /// Keeps an older configuration from replacing a newer one.
    pub writing: Mutex<()>,
}

impl Alertmanager {
    /// Writes the configuration for the current channels and has it loaded. The channels are already stored, so a failure is
    /// only logged; the next change or start tries again.
    pub async fn update(&self, store: &Store) {
        let _turn = self.writing.lock().await;
        let written = async {
            let channels = store.channels().await.map_err(io::Error::other)?;
            self.write(&configuration(&self.callback, &channels).to_string()).await
        };
        if let Err(error) = written.await {
            tracing::error!(%error, "configuration of Alertmanager not written");
            return;
        }
        // It also reads the file when it starts, and may not be in use
        let request = reqwest::Client::new().post(format!("{}/-/reload", self.url)).timeout(Duration::from_secs(3));
        match request.send().await.map(reqwest::Response::error_for_status) {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => tracing::error!(%error, "Alertmanager refused its configuration"),
            // On the first start it waits for the file
            Err(error) => tracing::info!(%error, "Alertmanager not reached"),
        }
    }

    /// Replaces the file at once, so nobody reads half of it. Only its owner may read it, because it holds secrets.
    async fn write(&self, text: &str) -> io::Result<()> {
        let new = self.directory.join("new");
        let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new).await?;
        file.write_all(text.as_bytes()).await?;
        file.sync_all().await?;
        fs::rename(new, self.directory.join(FILE)).await
    }
}

fn configuration(callback: &str, channels: &[Channel]) -> Value {
    let is_firing = "{{ if eq .Status \"firing\" }}";
    let either = |firing: &str, resolved: &str| format!("{is_firing}{firing}{{{{ else }}}}{resolved}{{{{ end }}}}");
    let title = either(Event::AlertFiring.title(), Event::AlertResolved.title());
    let text = "{{ range .Alerts }}{{ .Annotations.summary }}{{ end }}";
    let direct = |kind| {
        channels.iter().filter(move |c| c.is_active && c.kind == kind && c.events.contains(&Event::AlertFiring)).map(|channel| {
            let is_resolved_wanted = channel.events.contains(&Event::AlertResolved);
            (channel, channel.secret.as_deref().unwrap_or_default(), is_resolved_wanted)
        })
    };
    let telegram = direct(Kind::Telegram).filter_map(|(channel, token, is_resolved_wanted)| {
        Some(json!({
            "bot_token": token,
            "chat_id": channel.target.parse::<i64>().ok()?,
            "parse_mode": "",
            "message": format!("{title}\n{text}"),
            "send_resolved": is_resolved_wanted,
        }))
    });
    let webhooks = direct(Kind::Webhook).map(|(channel, key, is_resolved_wanted)| {
        let mut client = json!({ "follow_redirects": false });
        if !key.is_empty() {
            client["authorization"] = json!({ "credentials": key });
        }
        json!({
            "url": channel.target,
            "http_config": client,
            // The same as a `Notice`
            "payload": {
                "event": either("alert.firing", "alert.resolved"),
                "at_ms": either("{{ (index .Alerts 0).StartsAt.UnixMilli }}", "{{ (index .Alerts 0).EndsAt.UnixMilli }}"),
                "title": title,
                "text": text,
                "room": null,
            },
            "send_resolved": is_resolved_wanted,
        })
    });
    json!({
        "route": {
            "receiver": "service",
            "group_by": ["alertname"],
            // Reminds of an alert that goes on
            "repeat_interval": "1d",
            "routes": [{ "receiver": "direct", "matchers": ["alertname=\"ServiceDown\"", "job=\"api\""] }],
        },
        "receivers": [
            { "name": "service", "webhook_configs": [{ "url": callback }] },
            { "name": "direct", "telegram_configs": telegram.collect::<Vec<_>>(), "webhook_configs": webhooks.collect::<Vec<_>>() },
        ],
    })
}

#[cfg(test)]
mod tests {
    use sqlx::types::Json;
    use uuid::Uuid;

    use super::*;

    /// `deploy/check/alerts.sh` checks the same file with Alertmanager.
    #[test]
    fn writes_what_alertmanager_accepts() {
        let channel = |kind, target: &str, secret: Option<&str>, events: &[Event], is_active| Channel {
            id: Uuid::nil(),
            kind,
            target: target.into(),
            secret: secret.map(Into::into),
            events: Json(events.to_vec()),
            is_active,
        };
        let both = [Event::AlertFiring, Event::AlertResolved];
        let channels = [
            channel(Kind::Telegram, "-42", Some("1:token"), &both, true),
            channel(Kind::Webhook, "https://example.com/hook", Some("key"), &both, true),
            channel(Kind::Webhook, "http://10.0.0.1/", None, &both[..1], true),
            channel(Kind::Webhook, "https://example.com/off", None, &both, false),
            channel(Kind::Webhook, "https://example.com/other", None, &[Event::Live], true),
            channel(Kind::Browser, "", None, &both, true),
        ];
        let expected: Value = serde_json::from_str(include_str!("alertmanager.example.json")).unwrap();
        let actual = configuration("http://api:8081/hooks/alerts?secret=hook", &channels);
        assert_eq!(actual, expected, "{actual:#}");
    }
}
