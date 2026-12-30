//! Random secrets and signed playback parameters.

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::stream::Stream;

pub fn random_secret() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

pub fn hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret).to_vec()
}

pub fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A connection for watching, over FLV or WHEP. The media server asks the same question about both.
const CONNECTION: &str = "connection";
const PASS: &str = "pass";

/// What the signed path of a file opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignedFile {
    Live(Stream),
    /// A replay of the room.
    Replay(Uuid),
    Clip {
        room: Uuid,
        id: Uuid,
    },
    /// The MP4 file of a replay or clip.
    Download {
        room: Uuid,
        id: Uuid,
    },
}

impl SignedFile {
    pub fn room(self) -> Uuid {
        match self {
            Self::Live(stream) => stream.room,
            Self::Replay(room) | Self::Clip { room, .. } | Self::Download { room, .. } => room,
        }
    }
}

/// Signs addresses and passes. A signature opens only what it was made for.
#[derive(Clone)]
pub struct PlaybackSigner(Hmac<Sha256>);

impl PlaybackSigner {
    pub fn new(secret: &str) -> Self {
        // Hashing first gives a key of fixed size
        Self(Hmac::new(&hash_key(secret).into()))
    }

    fn mac(&self, kind: &str, subject: &str, detail: &str) -> Hmac<Sha256> {
        self.0.clone().chain_update(format!("{kind}|{subject}|{detail}"))
    }

    fn sign(&self, kind: &str, subject: &str, detail: &str) -> String {
        hex::encode(self.mac(kind, subject, detail).finalize().into_bytes())
    }

    fn is_signed(&self, kind: &str, subject: &str, detail: &str, signature: &str) -> bool {
        hex::decode(signature).is_ok_and(|s| self.mac(kind, subject, detail).verify_slice(&s).is_ok())
    }

    /// Proves that somebody knew the password with this hash.
    pub fn pass(&self, room: Uuid, password_hash: &str) -> String {
        self.sign(PASS, &room.to_string(), password_hash)
    }

    pub fn verify_pass(&self, room: Uuid, password_hash: &str, pass: &str) -> bool {
        self.is_signed(PASS, &room.to_string(), password_hash, pass)
    }

    /// Parameters of an FLV or WHEP address. `holder` has the parameters that tell for whom it is, or is empty.
    pub fn query(&self, stream: impl Into<Stream>, holder: &str, expires: u64) -> String {
        let signed = format!("exp={expires}{holder}");
        let signature = self.sign(CONNECTION, &stream.into().to_string(), &signed);
        format!("{signed}&sig={signature}")
    }

    /// Checks the parameters of an FLV or WHEP address. They must be exactly as signed, so nothing can be added or repeated.
    pub fn verify(&self, stream: impl Into<Stream>, query: &str, now: u64) -> bool {
        let Some((signed, signature)) = query.rsplit_once("&sig=") else { return false };
        let expires = signed.strip_prefix("exp=").and_then(|rest| rest.split('&').next()?.parse::<u64>().ok());
        expires.is_some_and(|expires| expires > now) && self.is_signed(CONNECTION, &stream.into().to_string(), signed, signature)
    }

    /// Path of the playlist of a live stream.
    pub fn live(&self, stream: impl Into<Stream>, expires: u64) -> String {
        let stream = stream.into();
        self.playlist(stream.app(), &stream.to_string(), expires)
    }

    /// Path of the playlist of a replay.
    pub fn replay(&self, room: Uuid, broadcast: Uuid, expires: u64) -> String {
        self.playlist("replay", &format!("{room}/{broadcast}"), expires)
    }

    /// Path of the playlist of a clip.
    pub fn clip(&self, room: Uuid, clip: Uuid, expires: u64) -> String {
        self.playlist("clip", &format!("{room}/{clip}"), expires)
    }

    /// Path of the MP4 file of a replay or clip.
    pub fn download(&self, room: Uuid, id: Uuid, expires: u64) -> String {
        self.file("download", &format!("{room}/{id}"), expires, &format!("{id}.mp4"))
    }

    fn playlist(&self, kind: &str, subject: &str, expires: u64) -> String {
        self.file(kind, subject, expires, "index.m3u8")
    }

    /// The signature is a directory, so it also covers the segments next to a playlist.
    fn file(&self, kind: &str, subject: &str, expires: u64, name: &str) -> String {
        format!("/{kind}/{subject}/{expires}/{}/{name}", self.sign(kind, subject, &expires.to_string()))
    }

    /// Tells what the path of a file opens, when it is signed.
    pub fn verify_file(&self, path: &str, now: u64) -> Option<SignedFile> {
        let parts: Vec<&str> = path.split('/').collect();
        let (kind, subject, opened, [expires, signature, name]) = match parts[..] {
            ["", kind @ ("live" | "low"), stream, ref rest @ ..] => {
                (kind, stream.to_owned(), SignedFile::Live(stream.parse().ok()?), rest.try_into().ok()?)
            }
            ["", kind @ ("replay" | "clip" | "download"), room, id, ref rest @ ..] => {
                let subject = format!("{room}/{id}");
                let (room, id) = (room.parse().ok()?, id.parse().ok()?);
                let opened = match kind {
                    "replay" => SignedFile::Replay(room),
                    "clip" => SignedFile::Clip { room, id },
                    _ => SignedFile::Download { room, id },
                };
                (kind, subject, opened, rest.try_into().ok()?)
            }
            _ => return None,
        };
        // Anything else, such as an encoded slash, could lead out of the directory
        let is_plain = name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
        let is_valid = expires.parse::<u64>().is_ok_and(|expires| expires > now);
        (is_plain && is_valid && self.is_signed(kind, &subject, expires, signature)).then_some(opened)
    }
}

fn hash_key(secret: &str) -> [u8; 64] {
    sha2::Sha512::digest(secret).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_signature_covers_the_directory() {
        let signer = PlaybackSigner::new("secret");
        let (room, broadcast) = (Uuid::new_v4(), Uuid::new_v4());
        let low = Stream { room, quality: Some(720) };
        let paths = [
            (signer.live(room, 100), SignedFile::Live(room.into())),
            (signer.live(low, 100), SignedFile::Live(low)),
            (signer.replay(room, broadcast, 100), SignedFile::Replay(room)),
            (signer.clip(room, broadcast, 100), SignedFile::Clip { room, id: broadcast }),
            (signer.download(room, broadcast, 100), SignedFile::Download { room, id: broadcast }),
        ];
        for (path, opened) in paths {
            let name = path.rsplit('/').next().unwrap();
            assert_eq!(signer.verify_file(&path, 99), Some(opened));
            assert_eq!(opened.room(), room);
            assert_eq!(signer.verify_file(&path.replace(name, "0-00001.ts"), 99), Some(opened));
            assert_eq!(signer.verify_file(&path, 100), None, "expired");
            assert_eq!(signer.verify_file(&path.replace("/100/", "/200/"), 99), None, "changed expiry");
            let directory = path.strip_suffix(name).unwrap();
            for id in [room, broadcast].map(|id| id.to_string()).iter().filter(|id| directory.contains(*id)) {
                assert_eq!(signer.verify_file(&path.replace(id, &Uuid::new_v4().to_string()), 99), None, "other id");
            }
            for file in ["..", "../index.m3u8", "..%2findex.m3u8", "", "a?b"] {
                assert_eq!(signer.verify_file(&format!("{directory}{file}"), 99), None, "{file}");
            }
        }
        assert!(
            ["/live/x", "/replay/x/y", "/clip/x/y", "/download/x", "/"].iter().all(|path| signer.verify_file(path, 99).is_none()),
            "malformed"
        );
    }

    #[test]
    fn signature_opens_only_its_kind() {
        let signer = PlaybackSigner::new("secret");
        let (room, other) = (Uuid::new_v4(), Uuid::new_v4());
        let query = signer.query(room, "", 100);
        let connection = query.split("sig=").nth(1).unwrap();
        let signature = |path: &str| path.rsplit('/').nth(1).unwrap().to_owned();
        let files = [
            signer.live(room, 100),
            signer.replay(room, other, 100),
            signer.clip(room, other, 100),
            signer.download(room, other, 100),
        ];

        assert!(signer.verify(room, &query, 99));
        for path in &files {
            assert!(!signer.verify(room, &format!("exp=100&sig={}", signature(path)), 99), "{path} as a connection");
            let others = files.iter().filter(|other| *other != path).map(|other| signature(other));
            for wrong in others.chain([connection.to_owned()]) {
                assert_eq!(signer.verify_file(&path.replace(&signature(path), &wrong), 99), None, "{path} with {wrong}");
            }
        }
        for kind in ["connection", "pass", "other", ""] {
            assert_eq!(signer.verify_file(&signer.playlist(kind, &room.to_string(), 100), 99), None, "unknown kind {kind}");
        }
    }

    #[test]
    fn playback_signature_is_bound_to_room_holder_and_expiry() {
        let signer = PlaybackSigner::new("secret");
        let (room, other) = (Uuid::new_v4(), Uuid::new_v4());
        let query = signer.query(room, "&user=a", 100);
        let signature = query.strip_prefix("exp=100&user=a&sig=").unwrap();

        assert!(signer.verify(room, &query, 99));
        assert!(!signer.verify(room, &query, 100), "expired");
        assert!(!signer.verify(other, &query, 99), "other room");
        assert!(!PlaybackSigner::new("other").verify(room, &query, 99), "other key");
        for changed in [
            format!("exp=200&user=a&sig={signature}"),
            format!("exp=100&user=b&sig={signature}"),
            format!("exp=100&sig={signature}"),
            format!("exp=200&{query}"),
            format!("{query}&exp=200"),
            format!("{query}&user=a"),
            format!("{query}&sig={signature}"),
            format!("sig={signature}&exp=100&user=a"),
            "exp=100&user=a&sig=zz".into(),
            "exp=100&user=a".into(),
            String::new(),
        ] {
            assert!(!signer.verify(room, &changed, 99), "{changed}");
        }
    }

    #[test]
    fn a_signature_opens_one_quality() {
        let signer = PlaybackSigner::new("secret");
        let room = Uuid::new_v4();
        let streams = [None, Some(720), Some(480)].map(|quality| Stream { room, quality });
        let signature = |path: &str| path.rsplit('/').nth(1).unwrap().to_owned();
        for (own, other) in streams.iter().flat_map(|own| streams.iter().map(move |other| (*own, *other))) {
            assert_eq!(signer.verify(other, &signer.query(own, "", 100), 99), own == other, "{own} as {other}");
            let (path, wrong) = (signer.live(own, 100), signer.live(other, 100));
            let changed = path.replace(&signature(&path), &signature(&wrong));
            assert_eq!(signer.verify_file(&changed, 99).is_some(), own == other, "{own} with the signature of {other}");
        }
    }

    #[test]
    fn a_pass_is_bound_to_room_and_password() {
        let signer = PlaybackSigner::new("secret");
        let (room, other) = (Uuid::new_v4(), Uuid::new_v4());
        let pass = signer.pass(room, "hash");
        assert!(signer.verify_pass(room, "hash", &pass));
        assert!(!signer.verify_pass(room, "new", &pass) && !signer.verify_pass(other, "hash", &pass));
        assert!(!signer.verify_pass(room, "hash", "") && !signer.verify_pass(room, "hash", "zz"));
    }
}
