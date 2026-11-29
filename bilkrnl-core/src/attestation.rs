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
