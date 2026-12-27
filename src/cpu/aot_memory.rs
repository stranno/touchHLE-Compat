/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Bounded, explicitly authorized RAM only. No raw guest pointer casts.
//! Writes are staged until the native block's exit and state are validated.
use std::ops::Range;

const MAX_WRITES: usize = 64;

#[derive(Clone, Copy, Default)]
struct Write {
    offset: usize,
    value: u32,
}

pub(super) struct Transaction<'a> {
    base: u32,
    bytes: &'a mut [u8],
    read_only: Range<u32>,
    writable: Range<u32>,
    writes: [Write; MAX_WRITES],
    count: usize,
}

impl<'a> Transaction<'a> {
    pub(super) fn new(
        bytes: &'a mut [u8], base: u32, read_only: Range<u32>, writable: Range<u32>,
    ) -> Result<Self, &'static str> {
        let end = u64::from(base) + bytes.len() as u64;
        let contained = |r: &Range<u32>| {
            r.start < r.end && r.start >= base && u64::from(r.end) <= end
                && r.start & 3 == 0 && r.end & 3 == 0
        };
        if end > 0x1_0000_0000 || !contained(&read_only) || !contained(&writable)
            || (read_only.start < writable.end && writable.start < read_only.end) {
            return Err("invalid or overlapping RAM windows");
        }
        Ok(Self {
            base, bytes, read_only, writable,
            writes: [Write::default(); MAX_WRITES], count: 0,
        })
    }

    fn offset(&self, address: u32, write: bool) -> Option<usize> {
        if address & 3 != 0 { return None; }
        let end = address.checked_add(4)?;
        let in_range = |r: &Range<u32>| address >= r.start && end <= r.end;
        if !in_range(&self.writable) && (write || !in_range(&self.read_only)) {
            return None;
        }
        let offset = address.checked_sub(self.base)? as usize;
        self.bytes.get(offset..offset.checked_add(4)?)?;
        Some(offset)
    }

    pub(super) fn read32(&self, address: u32) -> Option<u32> {
        let offset = self.offset(address, false)?;
        if let Some(w) = self.writes[..self.count].iter().rev().find(|w| w.offset == offset) {
            return Some(w.value);
        }
        let bytes: [u8; 4] = self.bytes.get(offset..offset + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    }

    pub(super) fn write32(&mut self, address: u32, value: u32) -> bool {
        let Some(offset) = self.offset(address, true) else { return false; };
        if let Some(w) = self.writes[..self.count].iter_mut().find(|w| w.offset == offset) {
            w.value = value;
            return true;
        }
        if self.count == self.writes.len() { return false; }
        self.writes[self.count] = Write { offset, value };
        self.count += 1;
        true
    }

    /// Preflight the entire batch before touching the overlay. Distinct,
    /// monotonically increasing addresses cannot alias each other.
    pub(super) fn write_words(&mut self, address: u32, values: &[u32]) -> bool {
        if values.is_empty() || values.len() > 9 { return false; }
        let mut offsets = [0usize; 9];
        let mut new_count = 0usize;
        for i in 0..values.len() {
            let Some(addr) = address.checked_add(4 * i as u32) else { return false; };
            let Some(offset) = self.offset(addr, true) else { return false; };
            offsets[i] = offset;
            if !self.writes[..self.count].iter().any(|w| w.offset == offset) {
                new_count += 1;
            }
        }
        if new_count > MAX_WRITES - self.count { return false; }
        for (&offset, &value) in offsets.iter().zip(values) {
            if let Some(w) = self.writes[..self.count].iter_mut().find(|w| w.offset == offset) {
                w.value = value;
            } else {
                self.writes[self.count] = Write { offset, value };
                self.count += 1;
            }
        }
        true
    }

    pub(super) fn has_writes(&self) -> bool { self.count != 0 }

    /// The offsets were checked against this same exclusively borrowed slice.
    /// No bytes are touched on Drop; invalid native output discards the overlay.
    pub(super) fn commit(self) {
        for w in &self.writes[..self.count] {
            self.bytes[w.offset..w.offset + 4].copy_from_slice(&w.value.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_permissions_alignment_and_overlay() {
        let mut bytes = [0u8; 64];
        bytes[..4].copy_from_slice(&7u32.to_le_bytes());
        let mut tx = Transaction::new(&mut bytes, 0x1000, 0x1000..0x1010, 0x1020..0x1040).unwrap();
        assert_eq!(tx.read32(0x1000), Some(7));
        assert_eq!(tx.read32(0x1010), None);
        assert_eq!(tx.read32(0x103e), None);
        assert_eq!(tx.read32(u32::MAX - 3), None);
        assert!(!tx.write32(0x1000, 8));
        assert!(!tx.write32(0x1010, 8));
        assert!(tx.write32(0x1020, 42));
        assert!(tx.write32(0x1020, 43));
        assert_eq!(tx.read32(0x1020), Some(43));
        tx.commit();
        assert_eq!(u32::from_le_bytes(bytes[32..36].try_into().unwrap()), 43);
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 7);
    }

    #[test]
    fn drop_discards_writes_and_capacity_is_bounded() {
        let mut bytes = [0u8; 512];
        {
            let mut tx = Transaction::new(&mut bytes, 0x1000, 0x1000..0x1004, 0x1004..0x1200).unwrap();
            for i in 0..MAX_WRITES {
                assert!(tx.write32(0x1004 + i as u32 * 4, 1));
            }
            assert!(!tx.write32(0x1004 + MAX_WRITES as u32 * 4, 1));
            assert_eq!(tx.read32(0x1004), Some(1));
        }
        assert!(bytes.iter().all(|&b| b == 0));
    }

    #[test]
    fn atomic_batch_preserves_prior_overlay_on_bounds_and_capacity_failure() {
        let mut bytes = [0u8; 512];
        let mut tx = Transaction::new(&mut bytes, 0x1000, 0x1000..0x1004, 0x1004..0x1200).unwrap();
        assert!(tx.write32(0x11fc, 42));
        assert!(!tx.write_words(0x11fc, &[99, 100]));
        assert_eq!(tx.read32(0x11fc), Some(42));
        for i in 0..62 {
            assert!(tx.write32(0x1004 + i * 4, 1));
        }
        // One slot left: overlapping first word must also remain unchanged.
        assert!(!tx.write_words(0x10f8, &[10, 20, 30]));
        assert_eq!(tx.read32(0x10f8), Some(1));
        assert_eq!(tx.read32(0x10fc), Some(0));
        assert!(tx.write_words(0x10f8, &[10, 20]));
        assert_eq!(tx.read32(0x10f8), Some(10));
        assert_eq!(tx.read32(0x10fc), Some(20));
        assert!(!tx.write_words(u32::MAX - 3, &[1, 2]));
        tx.commit();
    }

    #[test]
    fn refuses_overlap_and_outside_slice() {
        let mut bytes = [0; 32];
        assert!(Transaction::new(&mut bytes, 0x1000, 0x1000..0x1010, 0x1008..0x1020).is_err());
        assert!(Transaction::new(&mut bytes, 0x1000, 0x1000..0x1010, 0x1010..0x1024).is_err());
        assert!(Transaction::new(&mut bytes, 0xfffffff0, 0xfffffff0..0xfffffff4, 0xfffffff8..0xfffffffc).is_err());
    }
}
