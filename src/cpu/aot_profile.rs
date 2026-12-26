/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
use std::collections::HashMap;
use std::fmt::Write;
use std::time::{Duration, Instant};

const MASK: u32 = 15; // approximately 1 in 16 run entries
const MAX_KEYS: usize = 4096;
const MAX_REPORTED: usize = 96;

pub(crate) struct EntryProfile {
    rng: u32,
    runs: u64,
    samples: u64,
    counts: HashMap<(u32, bool), u64>,
    last_report: Instant,
}

impl EntryProfile {
    pub(crate) fn new() -> Self {
        Self {
            rng: 0x79d6_82a1,
            runs: 0,
            samples: 0,
            counts: HashMap::new(),
            last_report: Instant::now(),
        }
    }

    // Pseudorandom sampling avoids locking onto a repeating host call cycle.
    // Do not touch the guest register FFI on the unsampled path.
    pub(crate) fn sample_due(&mut self) -> bool {
        self.runs += 1;
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng & MASK == 0
    }

    pub(crate) fn record(&mut self, pc: u32, thumb: bool) {
        self.samples += 1;
        let key = (pc, thumb);
        if let Some(count) = self.counts.get_mut(&key) {
            *count += 1;
        } else if self.counts.len() < MAX_KEYS {
            self.counts.insert(key, 1);
        }
    }

    pub(crate) fn report_if_due(&mut self) -> Option<String> {
        if self.last_report.elapsed() < Duration::from_secs(3) { return None; }
        self.last_report = Instant::now();
        Some(self.snapshot())
    }

    fn snapshot(&self) -> String {
        let mut rows: Vec<_> = self.counts.iter().map(|(&key, &n)| (key, n)).collect();
        rows.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows.truncate(MAX_REPORTED);
        let listed: u64 = rows.iter().map(|row| row.1).sum();
        let mut result = format!("AOT_PROFILE v=1 runs={} samples={} omitted={} entries=",
                                 self.runs, self.samples, self.samples - listed);
        for (i, ((pc, thumb), count)) in rows.into_iter().enumerate() {
            if i != 0 { result.push(','); }
            let mode = if thumb { 't' } else { 'a' };
            write!(&mut result, "{pc:08x}:{mode}:{count}").unwrap();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_separate_and_counts_conserved() {
        let mut p = EntryProfile::new();
        for _ in 0..100 { p.sample_due(); }
        p.record(0x1000, true);
        p.record(0x1000, false);
        p.record(0x1000, true);
        assert_eq!(p.snapshot(), "AOT_PROFILE v=1 runs=100 samples=3 omitted=0 entries=00001000:t:2,00001000:a:1");
    }
    #[test]
    fn bounded_and_truncated() {
        let mut p = EntryProfile::new();
        for i in 0..MAX_KEYS + 300 { p.record(i as u32 * 4, false); }
        assert_eq!(p.counts.len(), MAX_KEYS);
        assert!(p.snapshot().contains(&format!("omitted={}", MAX_KEYS+300-MAX_REPORTED)));
        assert!(p.snapshot().len() < 4096);
    }
    #[test]
    fn sampling_rate() {
        let mut p = EntryProfile::new();
        let n = (0..160_000).filter(|_| p.sample_due()).count();
        assert!((9500..10500).contains(&n));
    }
}
