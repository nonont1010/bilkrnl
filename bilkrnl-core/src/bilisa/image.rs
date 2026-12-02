//! BilISA sealed RV32I image container (`BI32`), distinct from SoftISA `BIL1`.
//!
//! Raw bytecode fixtures may still be loaded without a header; see [`raw_code_slice`].

use alloc::vec::Vec;

use super::BilPath;
use crate::budget::ResourceBudget;
use crate::cap::{Cap, CapError};
use crate::image::MAX_CODE_LEN;

/// Little-endian magic for sealed BilISA RV32I images (not SoftISA [`crate::image::IMAGE_MAGIC`]).
pub const BILISA_IMAGE_MAGIC: [u8; 4] = *b"BI32";
pub const BILISA_HEADER_LEN: usize = 32;

/// Sealed BilISA image: header metadata + RV32I code bytes (no `BIL1` wrapper).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BilIsaImage {
    pub entry: u32,
    pub code: Vec<u8>,
    pub path: BilPath,
    pub initial_caps: Cap,
    pub budget: ResourceBudget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BilIsaImageError {
    TooShort,
    BadMagic([u8; 4]),
    Truncated { expected: usize, got: usize },
    EntryOob { entry: u32, code_len: u32 },
    Cap(CapError),
    CodeTooLarge(usize),
    ZeroMemPages,
    ReservedNonZero { offset: usize },
    InvalidPath(u8),
}

impl BilIsaImage {
    pub fn new(
        entry: u32,
        code: Vec<u8>,
        path: BilPath,
        initial_caps: Cap,
        budget: ResourceBudget,
    ) -> Result<Self, BilIsaImageError> {
        if budget.max_mem_pages == 0 {
            return Err(BilIsaImageError::ZeroMemPages);
        }
        if code.len() > MAX_CODE_LEN {
            return Err(BilIsaImageError::CodeTooLarge(code.len()));
        }
        if !code.is_empty() && entry as usize >= code.len() {
            return Err(BilIsaImageError::EntryOob {
                entry,
                code_len: code.len() as u32,
            });
        }
        Ok(Self {
            entry,
            code,
            path,
            initial_caps,
            budget,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(BILISA_HEADER_LEN + self.code.len());
        out.extend_from_slice(&BILISA_IMAGE_MAGIC);
        out.extend_from_slice(&self.entry.to_le_bytes());
        out.extend_from_slice(&(self.code.len() as u32).to_le_bytes());
        out.push(path_tag(self.path));
        out.push(self.initial_caps.as_u8());
        out.extend_from_slice(&[0u8; 2]); // reserved (must be 0)
        out.extend_from_slice(&self.budget.max_cycles.to_le_bytes());
        out.extend_from_slice(&self.budget.max_out_bytes.to_le_bytes());
        out.extend_from_slice(&self.budget.max_mem_pages.to_le_bytes());
        out.extend_from_slice(&[0u8; 2]); // pad (must be 0)
        out.extend_from_slice(&self.code);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, BilIsaImageError> {
        if bytes.len() < BILISA_HEADER_LEN {
            return Err(BilIsaImageError::TooShort);
        }
        let mut magic = [0u8; 4];
        magic.copy_from_slice(&bytes[0..4]);
        if magic != BILISA_IMAGE_MAGIC {
            return Err(BilIsaImageError::BadMagic(magic));
        }
        for off in 14..=15 {
            if bytes[off] != 0 {
                return Err(BilIsaImageError::ReservedNonZero { offset: off });
            }
        }
        for off in 30..=31 {
            if bytes[off] != 0 {
                return Err(BilIsaImageError::ReservedNonZero { offset: off });
            }
        }
        let entry = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let code_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let path = path_from_tag(bytes[12])?;
        let caps_raw = bytes[13];
        let initial_caps =
            Cap::from_u8(caps_raw).ok_or(BilIsaImageError::Cap(CapError::UnknownCap(caps_raw)))?;
        let max_cycles = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let max_out_bytes = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let max_mem_pages = u16::from_le_bytes(bytes[28..30].try_into().unwrap());
        let expected = BILISA_HEADER_LEN + code_len;
        if bytes.len() < expected {
            return Err(BilIsaImageError::Truncated {
                expected,
                got: bytes.len(),
            });
        }
        if code_len > MAX_CODE_LEN {
            return Err(BilIsaImageError::CodeTooLarge(code_len));
        }
        let code = bytes[BILISA_HEADER_LEN..BILISA_HEADER_LEN + code_len].to_vec();
        Self::new(
            entry,
            code,
            path,
            initial_caps,
            ResourceBudget::new(max_cycles, max_out_bytes, max_mem_pages),
        )
    }
}

/// If `bytes` begins with [`BILISA_IMAGE_MAGIC`], decode and return the RV32I payload; otherwise
/// treat the whole buffer as a raw RV32I blob (legacy fixtures and hand-built tests).
pub fn raw_code_slice(bytes: &[u8]) -> Result<&[u8], BilIsaImageError> {
    if bytes.len() >= 4 && bytes[..4] == BILISA_IMAGE_MAGIC {
        let img = BilIsaImage::decode(bytes)?;
        Ok(&bytes[BILISA_HEADER_LEN..BILISA_HEADER_LEN + img.code.len()])
    } else {
        Ok(bytes)
    }
}

fn path_tag(path: BilPath) -> u8 {
    match path {
        BilPath::V1 => 0,
        BilPath::V2 => 1,
    }
}

fn path_from_tag(tag: u8) -> Result<BilPath, BilIsaImageError> {
    match tag {
        0 => Ok(BilPath::V1),
        1 => Ok(BilPath::V2),
        other => Err(BilIsaImageError::InvalidPath(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilisa::{BilVm, PATH_TAG, PATH_TAG_V2};
    use crate::isa::{ExitReason, FaultKind, Op};

    fn sample_code() -> Vec<u8> {
        vec![Op::Halt as u8]
    }

    #[test]
    fn round_trip_v1_and_v2() {
        let v1 = BilIsaImage::new(
            0,
            sample_code(),
            BilPath::V1,
            Cap::Compute,
            ResourceBudget::new(16, 8, 1),
        )
        .unwrap();
        let decoded = BilIsaImage::decode(&v1.encode()).unwrap();
        assert_eq!(decoded, v1);

        let v2 = BilIsaImage::new(
            0,
            sample_code(),
            BilPath::V2,
            Cap::IoOutBounded,
            ResourceBudget::new(64, 32, 4),
        )
        .unwrap();
        assert_eq!(BilIsaImage::decode(&v2.encode()).unwrap(), v2);
        assert_eq!(decoded.path, BilPath::V1);
        assert_eq!(v2.path, BilPath::V2);
        let _ = (PATH_TAG, PATH_TAG_V2);
    }

    #[test]
    fn rejects_non_zero_reserved_at_14() {
        let mut bytes = BilIsaImage::new(
            0,
            sample_code(),
            BilPath::V1,
            Cap::Compute,
            ResourceBudget::new(8, 0, 1),
        )
        .unwrap()
        .encode();
        bytes[14] = 1;
        assert_eq!(
            BilIsaImage::decode(&bytes),
            Err(BilIsaImageError::ReservedNonZero { offset: 14 })
        );
    }

    #[test]
    fn rejects_non_zero_pad_at_30() {
        let mut bytes = BilIsaImage::new(
            0,
            sample_code(),
            BilPath::V1,
            Cap::Compute,
            ResourceBudget::new(8, 0, 1),
        )
        .unwrap()
        .encode();
        bytes[31] = 0xFF;
        assert_eq!(
            BilIsaImage::decode(&bytes),
            Err(BilIsaImageError::ReservedNonZero { offset: 31 })
        );
    }

    #[test]
    fn rejects_bad_magic_and_bil1() {
        let bil1 = crate::image::BytecodeImage::new(
            0,
            sample_code(),
            Cap::Compute,
            ResourceBudget::new(8, 0, 1),
        )
        .unwrap()
        .encode();
        assert!(matches!(
            BilIsaImage::decode(&bil1),
            Err(BilIsaImageError::BadMagic(_))
        ));
    }

    #[test]
    fn raw_code_slice_passes_through_or_strips_header() {
        let raw = sample_code();
        assert_eq!(raw_code_slice(&raw).unwrap(), raw.as_slice());

        let sealed = BilIsaImage::new(
            0,
            raw.clone(),
            BilPath::V1,
            Cap::Compute,
            ResourceBudget::new(8, 0, 1),
        )
        .unwrap()
        .encode();
        assert_eq!(raw_code_slice(&sealed).unwrap(), raw.as_slice());
    }

    #[test]
    fn bi32_header_word_is_not_an_instruction() {
        let hdr = u32::from_le_bytes(BILISA_IMAGE_MAGIC);
        let mut vm = BilVm::new(&hdr.to_le_bytes(), 0, ResourceBudget::new(8, 0, 1), Cap::Compute)
            .unwrap();
        let res = vm.run();
        assert_eq!(
            res.exit,
            ExitReason::Fault(FaultKind::IllegalOpcode((hdr & 0x7f) as u8))
        );
    }
}