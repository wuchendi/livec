//! Random secrets and signed playback parameters.

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub fn random_secret() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

pub fn hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret).to_vec()
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

const FLV: &str = "flv";

/// Signs addresses. A signature opens only the kind of address it was made for.
#[derive(Clone)]
pub struct PlaybackSigner(Hmac<Sha256>);

impl PlaybackSigner {
    pub fn new(secret: &str) -> Self {
        // Hashing first gives a key of fixed size
        Self(Hmac::new(&hash_key(secret).into()))
    }

    fn mac(&self, kind: &str, id: Uuid, expires: u64) -> Hmac<Sha256> {
        self.0.clone().chain_update(format!("{kind}|{id}|{expires}"))
    }

    fn sign(&self, kind: &str, id: Uuid, expires: u64) -> String {
        hex::encode(self.mac(kind, id, expires).finalize().into_bytes())
    }

    fn verify_kind(&self, kind: &str, id: Uuid, expires: u64, signature: &str, now: u64) -> bool {
        expires > now && hex::decode(signature).is_ok_and(|s| self.mac(kind, id, expires).verify_slice(&s).is_ok())
    }

    /// Parameters of an FLV address.
    pub fn query(&self, room: Uuid, expires: u64) -> String {
        format!("exp={expires}&sig={}", self.sign(FLV, room, expires))
    }

    /// Checks the parameters of an FLV address.
    pub fn verify(&self, room: Uuid, expires: u64, signature: &str, now: u64) -> bool {
        self.verify_kind(FLV, room, expires, signature, now)
    }

    /// Path of a playlist. The signature is a directory, so it also covers the segments next to the playlist.
    pub fn playlist(&self, kind: &str, id: Uuid, expires: u64) -> String {
        format!("/{kind}/{id}/{expires}/{}/index.m3u8", self.sign(kind, id, expires))
    }

    /// Checks the path of a playlist or segment.
    pub fn verify_file(&self, path: &str, now: u64) -> bool {
        let parts: Vec<&str> = path.split('/').collect();
        let ["", kind @ ("live" | "replay"), id, expires, signature, file] = parts[..] else { return false };
        // Anything else, such as an encoded slash, could lead out of the directory
        let is_plain = file.starts_with(|c: char| c.is_ascii_alphanumeric())
            && file.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
        let (Ok(id), Ok(expires)) = (id.parse(), expires.parse()) else { return false };
        is_plain && self.verify_kind(kind, id, expires, signature, now)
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
        let path = signer.playlist("live", Uuid::new_v4(), 100);
        let other = path.replacen(path.split('/').nth(2).unwrap(), &Uuid::new_v4().to_string(), 1);

        assert!(signer.verify_file(&path, 99));
        assert!(signer.verify_file(&path.replace("index.m3u8", "0-00001.ts"), 99));
        assert!(!signer.verify_file(&path, 100), "expired");
        assert!(!signer.verify_file(&path.replace("/100/", "/200/"), 99), "changed expiry");
        assert!(!signer.verify_file(&other, 99), "other room");
        for file in ["..", "../index.m3u8", "..%2findex.m3u8", "", "a?b"] {
            assert!(!signer.verify_file(&path.replace("index.m3u8", file), 99), "{file}");
        }
        assert!(!signer.verify_file("/live/x", 99) && !signer.verify_file("/", 99), "malformed");
    }

    #[test]
    fn signature_opens_only_its_kind() {
        let signer = PlaybackSigner::new("secret");
        let id = Uuid::new_v4();
        let query = signer.query(id, 100);
        let flv = query.split("sig=").nth(1).unwrap();
        let [live, replay] = ["live", "replay"].map(|kind| signer.playlist(kind, id, 100));

        assert!(signer.verify(id, 100, flv, 99));
        for (path, kind, other) in [(&live, "/live/", "/replay/"), (&replay, "/replay/", "/live/")] {
            let signature = path.split('/').nth(4).unwrap();
            assert!(signer.verify_file(path, 99), "{path}");
            assert!(!signer.verify(id, 100, signature, 99), "{path} as FLV");
            assert!(!signer.verify_file(&path.replace(signature, flv), 99), "{path} with the signature of FLV");
            assert!(!signer.verify_file(&path.replacen(kind, other, 1), 99), "{path} as {other}");
        }
        for kind in ["flv", "other", ""] {
            assert!(!signer.verify_file(&signer.playlist(kind, id, 100), 99), "unknown kind {kind}");
        }
    }

    #[test]
    fn playback_signature_is_bound_to_room_and_expiry() {
        let signer = PlaybackSigner::new("secret");
        let (room, other) = (Uuid::new_v4(), Uuid::new_v4());
        let query = signer.query(room, 100);
        let signature = query.split("sig=").nth(1).unwrap();

        assert!(signer.verify(room, 100, signature, 99));
        assert!(!signer.verify(room, 100, signature, 100), "expired");
        assert!(!signer.verify(room, 200, signature, 99), "changed expiry");
        assert!(!signer.verify(other, 100, signature, 99), "other room");
        assert!(!signer.verify(room, 100, "zz", 99), "malformed");
        assert!(!PlaybackSigner::new("other").verify(room, 100, signature, 99), "other key");
    }
}
