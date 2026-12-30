//! Sending an event through one channel.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::{Client, RequestBuilder, StatusCode, Url, redirect::Policy};
use serde_json::json;
use tokio::{net::lookup_host, sync::broadcast};

use super::{
    Notice,
    repo::{Channel, Delivery, Kind},
};
use crate::kit::credential::unix_now;

const TIMEOUT: Duration = Duration::from_secs(8);

/// Why an event did not arrive, with the status of the answer if there was one.
type Failure = (&'static str, Option<StatusCode>);

pub struct Sender {
    /// Such as `https://api.telegram.org`.
    pub telegram: String,
    /// Reaches the open pages of admins.
    pub browsers: broadcast::Sender<Arc<str>>,
}

impl Sender {
    pub fn new(telegram: String) -> Self {
        Self { telegram, browsers: broadcast::Sender::new(64) }
    }

    pub(super) async fn send(&self, channel: &Channel, notice: &Notice) -> Delivery {
        let start = Instant::now();
        let result = match channel.kind {
            Kind::Webhook => send_webhook(channel, notice).await,
            Kind::Telegram => self.send_telegram(channel, notice).await,
            Kind::Browser => {
                let text = serde_json::to_string(notice).unwrap_or_default();
                self.browsers.send(text.into()).map(|_| None).map_err(|_| ("no_browser", None))
            }
        };
        let (status, error) = match result {
            Ok(status) => (status, None),
            Err((error, status)) => (status, Some(error)),
        };
        if let Some(error) = error {
            tracing::warn!(channel = %channel.id, error, status = status.map(|s| s.as_u16()), "notification not delivered");
        }
        Delivery {
            kind: channel.kind,
            target: channel.target.clone(),
            event: json!(notice.event).as_str().unwrap_or_default().into(),
            text: notice.text.clone(),
            at_ms: i64::try_from(unix_now() * 1000).unwrap_or(i64::MAX),
            duration_ms: i32::try_from(start.elapsed().as_millis()).unwrap_or(i32::MAX),
            status_code: status.map(|status| status.as_u16().into()),
            error: error.map(Into::into),
        }
    }

    async fn send_telegram(&self, channel: &Channel, notice: &Notice) -> Result<Option<StatusCode>, Failure> {
        let url = format!("{}/bot{}/sendMessage", self.telegram, channel.secret.as_deref().unwrap_or_default());
        let message = json!({
            "chat_id": channel.target.parse::<i64>().unwrap_or_default(),
            "text": format!("{}\n{}", notice.title, notice.text),
            "link_preview_options": { "is_disabled": true },
        });
        let client = Client::builder().timeout(TIMEOUT).build().map_err(|_| ("unreachable", None))?;
        let status = answer(client.post(url).json(&message)).await?;
        match status {
            _ if status.is_success() => Ok(Some(status)),
            StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND => Err(("telegram_token", Some(status))),
            StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN => Err(("telegram_chat", Some(status))),
            _ => Err(("refused", Some(status))),
        }
    }
}

async fn send_webhook(channel: &Channel, notice: &Notice) -> Result<Option<StatusCode>, Failure> {
    let url = webhook_url(&channel.target).ok_or(("blocked", None))?;
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']).to_owned();
    let port = url.port_or_known_default().unwrap_or_default();
    let addresses: Vec<SocketAddr> = lookup_host((host.as_str(), port)).await.map_err(|_| ("unreachable", None))?.collect();
    if addresses.iter().any(|address| is_blocked(address.ip())) {
        return Err(("blocked", None));
    }
    // Connects to the checked addresses only; a redirect could lead elsewhere
    let client = Client::builder().timeout(TIMEOUT).redirect(Policy::none()).no_proxy().resolve_to_addrs(&host, &addresses);
    let request = client.build().map_err(|_| ("unreachable", None))?.post(url).json(notice);
    let status = answer(match &channel.secret {
        Some(key) => request.bearer_auth(key),
        None => request,
    })
    .await?;
    if status.is_success() { Ok(Some(status)) } else { Err(("refused", Some(status))) }
}

/// The error itself may hold a secret in its address.
async fn answer(request: RequestBuilder) -> Result<StatusCode, Failure> {
    let response = request.send().await;
    response.map(|response| response.status()).map_err(|e| (if e.is_timeout() { "timeout" } else { "unreachable" }, None))
}

/// The address of a webhook, unless it leads to something that no webhook has.
pub(super) fn webhook_url(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok().filter(|url| ["http", "https"].contains(&url.scheme()))?;
    let literal = url.host_str()?.trim_matches(['[', ']']).parse().ok();
    // Alertmanager takes braces for a template
    (!literal.is_some_and(is_blocked) && !text.contains("{{")).then_some(url)
}

/// Metadata of Alibaba Cloud and, over IPv6, of AWS; that of other providers is link-local.
const METADATA: [IpAddr; 2] =
    [IpAddr::V4(Ipv4Addr::new(100, 100, 100, 200)), IpAddr::V6(Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254))];

/// Addresses where cloud providers keep their metadata, and those that belong to nobody. Private ones are fine, because a
/// webhook may run next to the service.
fn is_blocked(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        ip if METADATA.contains(&ip) => true,
        IpAddr::V4(ip) => ip.octets()[0] == 0 || ip.is_link_local() || ip.is_multicast() || ip.octets()[0] >= 240,
        IpAddr::V6(ip) => ip.is_unspecified() || ip.is_unicast_link_local() || ip.is_multicast(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webhooks_do_not_lead_to_special_addresses() {
        let good =
            ["https://example.com/a?b=c", "http://10.0.0.1:3000", "http://localhost/x", "http://[::1]/", "http://100.64.0.1/"];
        for good in good {
            assert!(webhook_url(good).is_some(), "{good}");
        }
        let bad = [
            "",
            "example.com",
            "ftp://example.com",
            "file:///etc/passwd",
            "http://169.254.169.254/latest",
            "http://2852039166/",
            "http://100.100.100.200/latest/meta-data",
            "http://[::ffff:100.100.100.200]/",
            "http://[fd00:ec2::254]/",
            "http://0.0.0.0/",
            "http://224.0.0.1/",
            "http://255.255.255.255/",
            "http://[fe80::1]/",
            "http://[::ffff:169.254.169.254]/",
            "https://example.com/{{ .Status }}",
        ];
        for bad in bad {
            assert!(webhook_url(bad).is_none(), "{bad}");
        }
    }
}
