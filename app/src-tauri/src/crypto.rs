//! End-to-end encryption between two group devices (PRD §6): the relay only sees ciphertext.
//! Static-static ECDH (P-256, each device's long-term key) → HKDF-SHA256 → AES-256-GCM.
//! The AAD binds event id, sender and recipient, so the relay can't forge, replay to another
//! device or re-label a message: only the holder of the sender's private key could have made it.

use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
use aes_gcm::aead::Payload;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use hkdf::Hkdf;
use p256::{ecdsa::SigningKey, pkcs8::DecodePublicKey, PublicKey};
use sha2::{Digest, Sha256};

fn cipher(me: &SigningKey, peer_b64: &str) -> Option<Aes256Gcm> {
    let peer = PublicKey::from_public_key_der(&B64.decode(peer_b64).ok()?).ok()?;
    let shared = p256::ecdh::diffie_hellman(me.as_nonzero_scalar(), peer.as_affine());
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(None, shared.raw_secret_bytes()).expand(b"simrelay-e2e-v1", &mut key).ok()?;
    Aes256Gcm::new_from_slice(&key).ok()
}

/// `aad` = "event_id|from|to". Returns base64(nonce || ciphertext).
pub fn seal(me: &SigningKey, peer_b64: &str, aad: &str, plain: &[u8]) -> Option<String> {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).ok()?;
    let ct = cipher(me, peer_b64)?.encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: aad.as_bytes() }).ok()?;
    Some(B64.encode([&nonce[..], &ct].concat()))
}

pub fn open(me: &SigningKey, peer_b64: &str, aad: &str, sealed_b64: &str) -> Option<Vec<u8>> {
    let b = B64.decode(sealed_b64).ok()?;
    if b.len() < 12 + 16 {
        return None;
    }
    cipher(me, peer_b64)?.decrypt(Nonce::from_slice(&b[..12]), Payload { msg: &b[12..], aad: aad.as_bytes() }).ok()
}

/// Short, human-comparable fingerprint of a public key ("A1B2 C3D4 E5F6").
pub fn fingerprint(pub_b64: &str) -> String {
    let h = Sha256::digest(B64.decode(pub_b64).unwrap_or_default());
    h[..6].chunks(2).map(|c| format!("{:02X}{:02X}", c[0], c[1])).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::pkcs8::EncodePublicKey;

    fn key() -> SigningKey {
        let mut b = [7u8; 32];
        getrandom::fill(&mut b).unwrap();
        SigningKey::from_slice(&b).unwrap()
    }
    fn pubb64(k: &SigningKey) -> String {
        B64.encode(k.verifying_key().to_public_key_der().unwrap().as_bytes())
    }

    #[test]
    fn round_trip_and_tamper() {
        let (a, b, c) = (key(), key(), key());
        let sealed = seal(&a, &pubb64(&b), "e1|a|b", b"halo").unwrap();
        assert_eq!(open(&b, &pubb64(&a), "e1|a|b", &sealed).unwrap(), b"halo");
        assert!(open(&b, &pubb64(&a), "e1|a|c", &sealed).is_none(), "re-addressed");
        assert!(open(&b, &pubb64(&c), "e1|a|b", &sealed).is_none(), "wrong sender key");
        assert!(open(&c, &pubb64(&a), "e1|a|b", &sealed).is_none(), "not the recipient");
        assert_eq!(fingerprint(&pubb64(&a)).len(), 14);
    }
}
