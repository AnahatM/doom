//! Who built an artifact: check 3 of SPEC.md section 9.4, and section 13.

use crate::{refuse, Res};
use doom_code::{key_id, mac_hex, unhex, ED25519};
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{Map, Value};
use subtle::ConstantTimeEq;

/// More signatures than any artifact needs. Each one can cost a verification.
const MAX_SIGNATURES: usize = 64;

/// An Ed25519 key whose signatures are accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKey {
    key: VerifyingKey,
    id: String,
}

impl PublicKey {
    /// `None` if the bytes are not a public key, or are one that verifies signatures nobody made.
    pub fn new(bytes: &[u8; 32]) -> Option<PublicKey> {
        let key = VerifyingKey::from_bytes(bytes).ok().filter(|k| !k.is_weak())?;
        Some(PublicKey { key, id: key_id(bytes) })
    }

    pub fn bytes(&self) -> [u8; 32] {
        self.key.to_bytes()
    }

    /// Whether this key made the signature. There is only one accepted form of each signature.
    pub fn verifies(&self, text: &[u8], sig: &[u8; 64]) -> bool {
        self.key.verify_strict(text, &Signature::from_bytes(sig)).is_ok()
    }

    /// The first 16 hex digits of the SHA-256 of the key.
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// How signatures are treated.
#[derive(Debug, Clone, Copy, Default)]
pub struct Trust<'a> {
    /// The secret shared with the build, for the HMAC signatures of Part A.
    pub build_key: Option<&'a [u8]>,
    /// If there are any, one of them must have signed the artifact, and an HMAC does not count.
    pub keys: &'a [PublicKey],
    pub require_signature: bool,
}

/// Whose signature was verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signer {
    BuildKey,
    /// The id of a trusted Ed25519 key.
    Key(String),
}

/// `None` if nothing was verified and nothing had to be.
pub(crate) fn check(artifact: &Map<String, Value>, text: &str, trust: Trust) -> Res<Option<Signer>> {
    let required = trust.require_signature && trust.keys.is_empty();
    let mac = build_key(artifact.get("signature"), text, trust.build_key, required)?;
    if trust.keys.is_empty() {
        return Ok(mac.then_some(Signer::BuildKey));
    }
    match artifact.get("signatures") {
        Some(found) => public_key(found, text, trust.keys).map(Some),
        None => refuse("J003", "artifact has no Ed25519 signature; it did not come from a trusted build"),
    }
}

fn build_key(found: Option<&Value>, text: &str, key: Option<&[u8]>, required: bool) -> Res<bool> {
    match (key, found) {
        (None, _) if required => {
            refuse("J003", "a signature is required but no key to check it is configured")
        }
        (Some(_), None) if required => {
            refuse("J003", "artifact is unsigned; it did not come from the trusted build")
        }
        (None, _) | (Some(_), None) => Ok(false),
        (Some(key), Some(found)) => {
            let found = found.as_str().unwrap_or("");
            let good = mac_hex(key, text).unwrap_or_default();
            if !good.is_empty() && bool::from(found.as_bytes().ct_eq(good.as_bytes())) {
                Ok(true)
            } else {
                refuse("J003", "signature mismatch: the artifact was not produced by the trusted build")
            }
        }
    }
}

pub(crate) fn public_key(found: &Value, text: &str, keys: &[PublicKey]) -> Res<Signer> {
    let Some(found) = found.as_array().filter(|l| l.len() <= MAX_SIGNATURES) else {
        return refuse("J003", "malformed signatures");
    };
    for entry in found {
        let part = |key: &str| entry.get(key).and_then(Value::as_str);
        let entry_is_whole = entry.as_object().is_some_and(|e| e.len() == 3);
        let (Some(alg), Some(id), Some(sig), true) =
            (part("alg"), part("key_id"), part("sig"), entry_is_whole)
        else {
            return refuse("J003", "malformed signatures");
        };
        // The id only selects the key. Another algorithm or key does not count, for or against.
        for key in keys.iter().filter(|k| alg == ED25519 && k.id == id) {
            let sig = unhex(sig).map(|bytes| Signature::from_bytes(&bytes));
            if sig.is_some_and(|s| key.key.verify_strict(text.as_bytes(), &s).is_ok()) {
                return Ok(Signer::Key(key.id.clone()));
            }
        }
    }
    refuse("J003", "no valid signature by a trusted key")
}
