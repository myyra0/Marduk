//! Pure RE Engine TEX v10 -> v34 header and mip-table converter.

use std::fmt;

pub const TEX_MAGIC: u32 = 0x0058_4554; // "TEX\0"
pub const V10_HEADER_SIZE: usize = 32;
pub const V34_HEADER_SIZE: usize = 40;
pub const MIP_HEADER_SIZE: usize = 16;
pub const V34_EXTENSION: u32 = 34;

const OLD_FORMAT_EXTENSIONS: [u32; 4] = [8, 10, 11, 190_820_018];
const OFFSET_DELTA: u64 = (V34_HEADER_SIZE - V10_HEADER_SIZE) as u64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TexError {
    TruncatedHeader,
    InvalidMagic(u32),
    UnsupportedExtension(u32),
    InvalidMipCount(u8),
    TruncatedMipTable { expected: usize, actual: usize },
    MipOffsetOverflow,
}

impl fmt::Display for TexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader => write!(f, "TEX header smaller than {V10_HEADER_SIZE} bytes"),
            Self::InvalidMagic(magic) => write!(f, "invalid TEX magic 0x{magic:08X}"),
            Self::UnsupportedExtension(ext) => {
                write!(f, "TEX extension {ext} is not a pre-RTX v10-layout format")
            }
            Self::InvalidMipCount(count) => {
                write!(f, "TEX mip count {count} overflows v34 encoded mip byte")
            }
            Self::TruncatedMipTable { expected, actual } => {
                write!(
                    f,
                    "truncated TEX mip table: expected {expected} bytes, got {actual}"
                )
            }
            Self::MipOffsetOverflow => write!(f, "TEX mip offset overflowed u64"),
        }
    }
}

impl std::error::Error for TexError {}

/// Returns true if `header` starts with a pre-RTX TEX header needing v34 conversion.
pub fn tex_needs_conversion(header: &[u8]) -> bool {
    if header.len() < V10_HEADER_SIZE {
        return false;
    }
    let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if magic != TEX_MAGIC {
        return false;
    }
    let extension = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    OLD_FORMAT_EXTENSIONS.contains(&extension)
}

/// Converts a pre-RTX TEX (`extension` in `{8, 10, 11, 190820018}`) to v34 layout.
pub fn convert_tex_v10_to_v34(bytes: &[u8]) -> Result<Vec<u8>, TexError> {
    if bytes.len() < V10_HEADER_SIZE {
        return Err(TexError::TruncatedHeader);
    }

    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if magic != TEX_MAGIC {
        return Err(TexError::InvalidMagic(magic));
    }
    let extension = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if !OLD_FORMAT_EXTENSIONS.contains(&extension) {
        return Err(TexError::UnsupportedExtension(extension));
    }

    let mip_count = bytes[14];
    let img_count = bytes[15];
    let encoded_mip_count = mip_count
        .checked_mul(16)
        .ok_or(TexError::InvalidMipCount(mip_count))?;

    let mip_table_bytes = (mip_count as usize) * MIP_HEADER_SIZE;
    let payload_start = V10_HEADER_SIZE + mip_table_bytes;
    if bytes.len() < payload_start {
        return Err(TexError::TruncatedMipTable {
            expected: payload_start,
            actual: bytes.len(),
        });
    }

    let payload = &bytes[payload_start..];
    let mut out = Vec::with_capacity(V34_HEADER_SIZE + mip_table_bytes + payload.len());

    // 40-byte v34 header: magic(4), ext=34(4), width/height/unk1/unk2(6),
    // swapped img_count(1) + mip_count*16(1), type/unk6/unk7/flags(16), unk8=0(8).
    out.extend_from_slice(&bytes[0..4]);
    out.extend_from_slice(&V34_EXTENSION.to_le_bytes());
    out.extend_from_slice(&bytes[8..14]);
    out.push(img_count);
    out.push(encoded_mip_count);
    out.extend_from_slice(&bytes[16..32]);
    out.extend_from_slice(&0u64.to_le_bytes());

    for i in 0..mip_count as usize {
        let off = V10_HEADER_SIZE + i * MIP_HEADER_SIZE;
        let offset_img = u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap());
        let shifted = offset_img
            .checked_add(OFFSET_DELTA)
            .ok_or(TexError::MipOffsetOverflow)?;
        out.extend_from_slice(&shifted.to_le_bytes());
        out.extend_from_slice(&bytes[off + 8..off + MIP_HEADER_SIZE]);
    }

    out.extend_from_slice(payload);
    Ok(out)
}
