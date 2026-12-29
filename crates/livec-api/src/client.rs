//! Where a request comes from.

use std::net::{IpAddr, Ipv6Addr};

use axum::http::{HeaderMap, header::USER_AGENT};
use uuid::Uuid;

const MAX_USER_AGENT: usize = 300;

tokio::task_local! {
    static CURRENT: Client;
}

#[derive(Clone, Debug, Default)]
pub struct Client {
    pub ip: Option<IpAddr>,
    pub user_agent: Option<String>,
    /// Finds the log lines of the request.
    pub request_id: Option<Uuid>,
}

impl Client {
    /// The front sets `X-Real-IP` on every request, so clients cannot choose it.
    pub fn of(headers: &HeaderMap) -> Self {
        let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        Self {
            ip: text("x-real-ip").and_then(|ip| ip.parse::<IpAddr>().ok()).map(|ip| ip.to_canonical()),
            user_agent: text(USER_AGENT.as_str()).map(|agent| agent.chars().take(MAX_USER_AGENT).collect()),
            request_id: Some(Uuid::new_v4()),
        }
    }

    /// Makes this the current client while the future runs.
    pub async fn scope<F: Future>(self, future: F) -> F::Output {
        CURRENT.scope(self, future).await
    }

    /// The client of the running request, or an empty one for what the service does by itself.
    pub fn current() -> Self {
        CURRENT.try_with(Clone::clone).unwrap_or_default()
    }

    /// What one customer of a provider has: an IPv4 address or an IPv6 /64 network.
    pub fn network(&self) -> Option<IpAddr> {
        self.ip.map(|ip| match ip {
            IpAddr::V4(_) => ip,
            IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() & (u128::MAX << 64)).into(),
        })
    }
}
