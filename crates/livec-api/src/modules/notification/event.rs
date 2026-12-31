//! What channels can tell about.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{kit::credential::unix_now, store::Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    #[serde(rename = "alert.firing")]
    AlertFiring,
    #[serde(rename = "alert.resolved")]
    AlertResolved,
    #[serde(rename = "broadcast.remind")]
    Remind,
    #[serde(rename = "broadcast.live")]
    Live,
    #[serde(rename = "broadcast.interrupt")]
    Interrupt,
    #[serde(rename = "broadcast.resume")]
    Resume,
    #[serde(rename = "broadcast.end")]
    End,
    #[serde(rename = "replay.ready")]
    ReplayReady,
    #[serde(rename = "replay.fail")]
    ReplayFail,
    #[serde(rename = "report.create")]
    Report,
    /// Asked for by an admin, so no channel can choose it.
    #[serde(rename = "test", skip_deserializing)]
    Test,
}

impl Event {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::AlertFiring => "🔴 告警",
            Self::AlertResolved => "🟢 告警恢复",
            Self::Remind => "⏰ 直播即将开始",
            Self::Live => "▶️ 开始直播",
            Self::Interrupt => "⚠️ 直播中断",
            Self::Resume => "▶️ 直播恢复",
            Self::End => "⏹️ 直播结束",
            Self::ReplayReady => "🎬 回放已生成",
            Self::ReplayFail => "❌ 回放生成失败",
            Self::Report => "🚩 收到举报",
            Self::Test => "🔔 测试通知",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct NoticeRoom {
    pub id: Uuid,
    pub name: String,
    #[serde(skip)]
    pub owner_id: Option<Uuid>,
}

/// An event with its texts. Webhooks get it as it is.
#[derive(Clone, Debug, Serialize)]
pub struct Notice {
    pub event: Event,
    pub at_ms: u64,
    pub title: &'static str,
    pub text: String,
    /// Missing for alerts, tests and meetings.
    pub room: Option<NoticeRoom>,
}

impl Notice {
    pub(super) fn new(event: Event, text: String) -> Self {
        Self { event, at_ms: unix_now() * 1000, title: event.title(), text, room: None }
    }
}

impl Store {
    /// Tells about something in a room that is already stored. `detail` follows the name of the room.
    pub(crate) fn announce(&self, event: Event, room: Uuid, detail: Option<String>) {
        // A deleted room is of no interest any more
        let Some(room) = self.room(room) else { return };
        let text = detail.map_or_else(|| room.name.clone(), |detail| format!("{}，{detail}", room.name));
        let room = NoticeRoom { id: room.id, name: room.name, owner_id: room.owner_id };
        self.send_notice(Notice { room: Some(room), ..Notice::new(event, text) });
    }

    /// The same for a meeting, which only the text names.
    pub(crate) fn announce_in_meeting(&self, event: Event, meeting: &str, detail: &str) {
        self.send_notice(Notice::new(event, format!("{meeting}，{detail}")));
    }
}

/// Such as `1 小时 2 分`.
pub(crate) fn duration_text(milliseconds: i64) -> String {
    let minutes = milliseconds / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "不到 1 分钟".into(),
        (0, minutes) => format!("{minutes} 分钟"),
        (hours, minutes) => format!("{hours} 小时 {minutes} 分"),
    }
}
