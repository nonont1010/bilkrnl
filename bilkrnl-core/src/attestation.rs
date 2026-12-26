//! Append-only bounded attestation log of chamber ratify decisions (PRI-02).
//!
//! Records wrap digests around dispose→[`crate::chamber::chamber_ratify`]; they
//! never bypass the chamber trust gate.

use core::fmt;

/// Ratify outcome recorded in the log (mirrors chamber decision, not a bypass).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttestationDecision {
    Ratified,
    Reject,
}

impl AttestationDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            AttestationDecision::Ratified => "ratified",
            AttestationDecision::Reject => "reject",
        }
    }
}

impl fmt::Display for AttestationDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One attestation line: image / policy / artifact digests + decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttestationRecord {
    pub image_digest: [u8; 32],
    pub policy_digest: [u8; 32],
    pub artifact_digest: [u8; 32],
    pub decision: AttestationDecision,
}

/// Domain separation prefix for local-only HMAC-SHA256 attestation quotes.
pub const QUOTE_MAGIC: [u8; 8] = *b"BKATTQ1\0";

/// Local-only signed attestation quote (RFC 2104 HMAC-SHA256 over canonical record + nonce).
/// Uses a local shared key (`key_id` selects key slot); requires no external CA or crates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttestationQuote {
    pub record: AttestationRecord,
    pub key_id: u32,
    pub nonce: [u8; 32],
    pub mac: [u8; 32],
}

/// Pure `no_std` RFC 2104 HMAC-SHA256 built solely on `sha2::Sha256`.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    const BLOCK: usize = 64;
    let mut k_pad = [0u8; BLOCK];
    if key.len() > BLOCK {
        let kh = crate::digest::sha256(key);
        k_pad[..32].copy_from_slice(&kh);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k_pad[i];
        opad[i] ^= k_pad[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let out = outer.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn quote_payload(record: &AttestationRecord, key_id: u32, nonce: &[u8; 32]) -> [u8; 141] {
    let mut buf = [0u8; 141];
    buf[0..8].copy_from_slice(&QUOTE_MAGIC);
    buf[8..40].copy_from_slice(&record.image_digest);
    buf[40..72].copy_from_slice(&record.policy_digest);
    buf[72..104].copy_from_slice(&record.artifact_digest);
    buf[104] = match record.decision {
        AttestationDecision::Ratified => 1,
        AttestationDecision::Reject => 0,
    };
    buf[105..109].copy_from_slice(&key_id.to_le_bytes());
    buf[109..141].copy_from_slice(nonce);
    buf
}

impl AttestationRecord {
    /// Sign this attestation record locally with HMAC-SHA256 bound to `key_id` and `nonce`.
    pub fn sign_quote(&self, key: &[u8], key_id: u32, nonce: [u8; 32]) -> AttestationQuote {
        let payload = quote_payload(self, key_id, &nonce);
        let mac = hmac_sha256(key, &payload);
        AttestationQuote {
            record: *self,
            key_id,
            nonce,
            mac,
        }
    }
}

impl AttestationQuote {
    /// Constant-time verification against `key`, `expected_key_id`, and `expected_nonce`.
    pub fn verify(&self, key: &[u8], expected_key_id: u32, expected_nonce: &[u8; 32]) -> bool {
        if self.key_id != expected_key_id || !ct_eq_32(&self.nonce, expected_nonce) {
            return false;
        }
        let payload = quote_payload(&self.record, self.key_id, &self.nonce);
        let expected_mac = hmac_sha256(key, &payload);
        ct_eq_32(&self.mac, &expected_mac)
    }
}

#[cfg(test)]
mod quote_tests {
    use super::*;

    #[test]
    fn rfc4231_case1_hmac_sha256() {
        let key = [0x0bu8; 20];
        let msg = b"Hi There";
        let expected = [
            0xb0, 0x34, 0x4c, 0x61, 0xd8, 0xdb, 0x38, 0x53, 0x5c, 0xa8, 0xaf, 0xce, 0xaf, 0x0b,
            0xf1, 0x2b, 0x88, 0x1d, 0xc2, 0x00, 0xc9, 0x83, 0x3d, 0xa7, 0x26, 0xe9, 0x37, 0x6c,
            0x2e, 0x32, 0xcf, 0xf7,
        ];
        assert_eq!(hmac_sha256(&key, msg), expected);
    }

    #[test]
    fn quote_sign_verify_and_tamper_reject() {
        let rec = AttestationRecord {
            image_digest: [0x11; 32],
            policy_digest: [0x22; 32],
            artifact_digest: [0x33; 32],
            decision: AttestationDecision::Ratified,
        };
        let key = b"local-enclave-dev-key";
        let nonce = [0x44; 32];
        let q = rec.sign_quote(key, 7, nonce);
        assert!(q.verify(key, 7, &nonce));
        assert!(!q.verify(b"wrong-key", 7, &nonce));
        assert!(!q.verify(key, 8, &nonce));
        let bad_nonce = [0x45; 32];
        assert!(!q.verify(key, 7, &bad_nonce));
        let mut tampered = q;
        tampered.record.artifact_digest[0] ^= 1;
        assert!(!tampered.verify(key, 7, &nonce));
    }
}

/// Fixed-capacity append-only log. When full, further appends are dropped
/// (returns `false`) so early entries remain.
pub struct AttestationLog {
    entries: [Option<AttestationRecord>; CAPACITY],
    len: usize,
}

/// Default bound for L1 (16–32 per plan).
pub const CAPACITY: usize = 32;

impl Default for AttestationLog {
    fn default() -> Self {
        Self::new()
    }
}

impl AttestationLog {
    pub const fn new() -> Self {
        Self {
            entries: [None; CAPACITY],
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn capacity(&self) -> usize {
        CAPACITY
    }

    /// Append a record. Returns `false` if the log is full (record not stored).
    pub fn append(&mut self, record: AttestationRecord) -> bool {
        if self.len >= CAPACITY {
            return false;
        }
        self.entries[self.len] = Some(record);
        self.len += 1;
        true
    }

    /// Iterate records in append order.
    pub fn iter(&self) -> impl Iterator<Item = &AttestationRecord> {
        self.entries[..self.len]
            .iter()
            .filter_map(|slot| slot.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(tag: u8, decision: AttestationDecision) -> AttestationRecord {
        let mut image = [0u8; 32];
        image[0] = tag;
        AttestationRecord {
            image_digest: image,
            policy_digest: [1u8; 32],
            artifact_digest: [2u8; 32],
            decision,
        }
    }

    #[test]
    fn append_and_iterate() {
        let mut log = AttestationLog::new();
        assert!(log.is_empty());
        assert!(log.append(rec(1, AttestationDecision::Ratified)));
        assert!(log.append(rec(2, AttestationDecision::Reject)));
        assert_eq!(log.len(), 2);
        let tags: alloc::vec::Vec<u8> = log.iter().map(|r| r.image_digest[0]).collect();
        assert_eq!(tags, alloc::vec![1, 2]);
        assert_eq!(
            log.iter().map(|r| r.decision).collect::<alloc::vec::Vec<_>>(),
            alloc::vec![AttestationDecision::Ratified, AttestationDecision::Reject]
        );
    }

    #[test]
    fn respects_capacity() {
        let mut log = AttestationLog::new();
        for i in 0..CAPACITY {
            assert!(log.append(rec(i as u8, AttestationDecision::Ratified)));
        }
        assert!(!log.append(rec(0xff, AttestationDecision::Reject)));
        assert_eq!(log.len(), CAPACITY);
        assert_eq!(log.iter().count(), CAPACITY);
    }
}
