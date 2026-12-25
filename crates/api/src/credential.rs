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

#[derive(Clone)]
pub struct PlaybackSigner(Hmac<Sha256>);

impl PlaybackSigner {
    pub fn new(secret: &str) -> Self {
        // Hashing first gives a key of fixed size
        Self(Hmac::new(&hash_key(secret).into()))
    }

    fn mac(&self, room: Uuid, expires: u64) -> Hmac<Sha256> {
        self.0.clone().chain_update(format!("{room}|{expires}"))
    }

    fn sign(&self, id: Uuid, expires: u64) -> String {
        hex::encode(self.mac(id, expires).finalize().into_bytes())
    }

    pub fn query(&self, room: Uuid, expires: u64) -> String {
        format!("exp={expires}&sig={}", self.sign(room, expires))
    }

    /// Path of a playlist. The signature is a directory, so it also covers the segments next to the playlist.
    pub fn playlist(&self, kind: &str, id: Uuid, expires: u64) -> String {
        format!("/{kind}/{id}/{expires}/{}/index.m3u8", self.sign(id, expires))
    }

    /// Checks the path of a playlist or segment.
    pub fn verify_file(&self, path: &str, now: u64) -> bool {
        let parts: Vec<&str> = path.split('/').collect();
        let ["", _, id, expires, signature, file] = parts[..] else { return false };
        // Anything else, such as an encoded slash, could lead out of the directory
        let is_plain = file.starts_with(|c: char| c.is_ascii_alphanumeric())
            && file.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
        let (Ok(id), Ok(expires)) = (id.parse(), expires.parse()) else { return false };
        is_plain && self.verify(id, expires, signature, now)
    }

    pub fn verify(&self, room: Uuid, expires: u64, signature: &str, now: u64) -> bool {
        expires > now && hex::decode(signature).is_ok_and(|s| self.mac(room, expires).verify_slice(&s).is_ok())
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
