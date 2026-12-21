//! What the audio thread shows the panel: output levels, a scope trace, the
//! player's breath, the vibrato and held notes. Plain atomics, so neither
//! side ever waits for the other.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// Points in the scope trace.
pub const SCOPE_LEN: usize = 384;
/// Output samples per scope point: 384 × 2 = 16 ms at 48 kHz, a few
/// cycles of a mid-range note.
const SCOPE_STRIDE: usize = 2;

#[derive(Debug, Default)]
struct AtomicF32(AtomicU32);

impl AtomicF32 {
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
}

#[derive(Debug)]
pub struct Status {
    peak_l: AtomicF32,
    peak_r: AtomicF32,
    breath: AtomicF32,
    vibrato: AtomicF32,
    held: [AtomicU64; 2],
    scope: Box<[AtomicF32]>,
    scope_pos: AtomicUsize,
    /// Samples since the last scope point (audio thread only).
    scope_skip: AtomicUsize,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            peak_l: AtomicF32::default(),
            peak_r: AtomicF32::default(),
            breath: AtomicF32::default(),
            vibrato: AtomicF32::default(),
            held: Default::default(),
            scope: (0..SCOPE_LEN).map(|_| AtomicF32::default()).collect(),
            scope_pos: AtomicUsize::new(0),
            scope_skip: AtomicUsize::new(0),
        }
    }
}

impl Status {
    /// Records a block of output: its peaks and the scope trace.
    pub fn record(&self, left: &[f32], right: &[f32]) {
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        self.peak_l.set(self.peak_l.get().max(peak(left)));
        self.peak_r.set(self.peak_r.get().max(peak(right)));
        let mut skip = self.scope_skip.load(Relaxed);
        let mut pos = self.scope_pos.load(Relaxed);
        for (l, r) in left.iter().zip(right) {
            skip += 1;
            if skip >= SCOPE_STRIDE {
                skip = 0;
                self.scope[pos].set(0.5 * (l + r));
                pos = (pos + 1) % SCOPE_LEN;
            }
        }
        self.scope_skip.store(skip, Relaxed);
        self.scope_pos.store(pos, Relaxed);
    }

    /// Peaks since the last call.
    pub fn take_peaks(&self) -> (f32, f32) {
        let p = (self.peak_l.get(), self.peak_r.get());
        self.peak_l.set(0.0);
        self.peak_r.set(0.0);
        p
    }

    /// The scope trace, oldest point first.
    pub fn scope(&self, into: &mut Vec<f32>) {
        into.clear();
        let pos = self.scope_pos.load(Relaxed);
        into.extend((0..SCOPE_LEN).map(|i| self.scope[(pos + i) % SCOPE_LEN].get()));
    }

    pub fn set_player(&self, breath: f32, vibrato: f32) {
        self.breath.set(breath);
        self.vibrato.set(vibrato);
    }

    /// How hard the newest note is blown, 0..1.
    pub fn breath(&self) -> f32 {
        self.breath.get()
    }

    /// The vibrato's position in cycles, 0..1.
    pub fn vibrato(&self) -> f32 {
        self.vibrato.get()
    }

    pub fn set_notes(&self, is_down: impl Fn(u8) -> bool) {
        for (word, b) in self.held.iter().enumerate() {
            let mut v = 0u64;
            for i in 0..64 {
                if is_down((word * 64 + i) as u8) {
                    v |= 1 << i;
                }
            }
            b.store(v, Relaxed);
        }
    }

    /// Notes sounding and not released.
    pub fn held(&self, into: &mut Vec<u8>) {
        into.clear();
        for (word, b) in self.held.iter().enumerate() {
            let v = b.load(Relaxed);
            for i in 0..64 {
                if v & (1 << i) != 0 {
                    into.push((word * 64 + i) as u8);
                }
            }
        }
    }
}
