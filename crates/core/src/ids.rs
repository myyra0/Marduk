//! Opaque local identities. Storage owns allocation and serialization; numeric
//! order is never file priority.

macro_rules! local_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            pub fn new(value: u64) -> Self {
                Self(value)
            }

            pub fn get(self) -> u64 {
                self.0
            }
        }
    };
}

local_id!(ProfileId);
local_id!(MemberId);
local_id!(InstalledRevisionId);
local_id!(ModId);

/// Profile-scoped content token.
///
/// It is the SHA-256 over `marduk-profile-revision-v1`, a zero byte, the 8-byte
/// little-endian profile ID and the 32 raw digest bytes of that profile's
/// `modlist.toml`. The token therefore separates two profiles whose modlists are
/// byte-identical, and it is not either document's `at` hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfileRevision([u8; 32]);

impl ProfileRevision {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Lowercase hex, the only wire spelling.
    pub fn to_hex(self) -> String {
        let mut output = String::with_capacity(64);
        for byte in self.0 {
            use std::fmt::Write as _;
            write!(&mut output, "{byte:02x}").expect("writing to a string cannot fail");
        }
        output
    }

    /// Synthetic fixture token: the value occupies the first eight bytes and
    /// the rest stay zero. Persisted tokens always come from [`Self::from_bytes`]
    /// over the scoped SHA-256, never from this helper.
    pub fn from_u64(value: u64) -> Self {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&value.to_le_bytes());
        Self(bytes)
    }

    /// The first eight bytes as an integer, for synthetic comparisons only.
    pub fn get(self) -> u64 {
        u64::from_le_bytes(self.0[..8].try_into().expect("eight bytes"))
    }

    pub fn parse_hex(value: &str) -> Option<Self> {
        if value.len() != 64 {
            return None;
        }
        let mut bytes = [0u8; 32];
        for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
            let high = hex_digit(pair[0])?;
            let low = hex_digit(pair[1])?;
            bytes[index] = high << 4 | low;
        }
        Some(Self(bytes))
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}
