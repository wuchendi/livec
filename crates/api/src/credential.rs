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

    /// Path of a replay. The signature is a directory, so it also covers the segments next to the playlist.
    pub fn replay_path(&self, recording: Uuid, expires: u64) -> String {
        format!("/replay/{recording}/{expires}/{}/index.m3u8", self.sign(recording, expires))
    }

    pub fn verify_replay(&self, path: &str, now: u64) -> bool {
        let mut parts = path.strip_prefix("/replay/").unwrap_or_default().split('/');
        let (Some(Ok(recording)), Some(Ok(expires)), Some(signature)) =
            (parts.next().map(str::parse), parts.next().map(str::parse), parts.next())
        else {
            return false;
        };
        self.verify(recording, expires, signature, now)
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
    fn replay_signature_covers_the_directory() {
        let signer = PlaybackSigner::new("secret");
        let path = signer.replay_path(Uuid::new_v4(), 100);
        let other = path.replacen(path.split('/').nth(2).unwrap(), &Uuid::new_v4().to_string(), 1);

        assert!(signer.verify_replay(&path, 99));
        assert!(signer.verify_replay(&path.replace("index.m3u8", "0-00001.ts"), 99));
        assert!(!signer.verify_replay(&path, 100), "expired");
        assert!(!signer.verify_replay(&path.replace("/100/", "/200/"), 99), "changed expiry");
        assert!(!signer.verify_replay(&other, 99), "other recording");
        assert!(!signer.verify_replay("/replay/x", 99) && !signer.verify_replay("/", 99), "malformed");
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
