//! Names of live streams in the media server.

use std::{fmt, str::FromStr};

use uuid::Uuid;

/// The lower qualities, by the short side of the picture.
pub const QUALITIES: [u32; 2] = [720, 480];

/// The original of a room, or a lower quality of it. Its name is `<room>` or `<room>-<quality>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stream {
    pub room: Uuid,
    pub quality: Option<u32>,
}

impl Stream {
    pub fn vhost(self) -> &'static str {
        if self.quality.is_some() { "low" } else { "__defaultVhost__" }
    }

    /// The app in the media server, and the first part of public paths.
    pub fn app(self) -> &'static str {
        if self.quality.is_some() { "low" } else { "live" }
    }

    /// What the parameters of an address start with, so that it reaches the vhost.
    pub fn vhost_parameter(self) -> &'static str {
        if self.quality.is_some() { "vhost=low&" } else { "" }
    }
}

impl From<Uuid> for Stream {
    fn from(room: Uuid) -> Self {
        Self { room, quality: None }
    }
}

impl fmt::Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.room)?;
        self.quality.map_or(Ok(()), |quality| write!(f, "-{quality}"))
    }
}

/// Accepts exactly the names that `Display` gives.
impl FromStr for Stream {
    type Err = ();

    fn from_str(name: &str) -> Result<Self, ()> {
        let (room, _) = name.split_at_checked(36).ok_or(())?;
        let room = Uuid::parse_str(room).map_err(|_| ())?;
        let mut streams = [None].into_iter().chain(QUALITIES.map(Some)).map(|quality| Self { room, quality });
        // Uuids can also be written in other ways
        streams.find(|stream| stream.to_string() == name).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_leads_back_to_its_room() {
        let room = Uuid::new_v4();
        for quality in [None, Some(720), Some(480)] {
            let stream = Stream { room, quality };
            assert_eq!(stream.to_string().parse(), Ok(stream));
        }
        let upper = room.to_string().to_uppercase();
        for wrong in ["", "-720", &upper, &format!("{upper}-720"), &room.simple().to_string()] {
            assert!(wrong.parse::<Stream>().is_err(), "{wrong}");
        }
        for suffix in ["-360", "-0720", "-720-480", "-720 ", "720", "-", "/", "%2d720"] {
            assert!(format!("{room}{suffix}").parse::<Stream>().is_err(), "{suffix}");
        }
    }
}
