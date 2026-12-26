/// Bounds-checked little-endian reads.
pub(crate) trait Bytes {
    fn u8_at(&self, offset: usize) -> Option<u8>;
    fn u16_at(&self, offset: usize) -> Option<u16>;
    fn u32_at(&self, offset: usize) -> Option<u32>;
    fn u64_at(&self, offset: usize) -> Option<u64>;
    fn slice_at(&self, offset: usize, len: usize) -> Option<&[u8]>;
}

impl Bytes for [u8] {
    fn u8_at(&self, offset: usize) -> Option<u8> {
        self.get(offset).copied()
    }

    fn u16_at(&self, offset: usize) -> Option<u16> {
        self.get(offset..)?
            .first_chunk()
            .map(|b| u16::from_le_bytes(*b))
    }

    fn u32_at(&self, offset: usize) -> Option<u32> {
        self.get(offset..)?
            .first_chunk()
            .map(|b| u32::from_le_bytes(*b))
    }

    fn u64_at(&self, offset: usize) -> Option<u64> {
        self.get(offset..)?
            .first_chunk()
            .map(|b| u64::from_le_bytes(*b))
    }

    fn slice_at(&self, offset: usize, len: usize) -> Option<&[u8]> {
        self.get(offset..offset.checked_add(len)?)
    }
}

pub(crate) fn utf16_to_wtf8(bytes: &[u8]) -> Vec<u8> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let mut name = Vec::with_capacity(units.len());
    winfinite_core::wtf8::encode_wide(&units, &mut name);
    name
}
