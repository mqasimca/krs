//! The single-CPU q35 adapter checks the HPET period before sampling.
#[derive(Default)]
pub struct Clock {
    last_ns: u64,
}

impl Clock {
    /// A high-low-high read must agree across the low word. Bound
    /// retries so a broken device cannot hold the interrupt path.
    pub fn read(&mut self, mut words: impl FnMut() -> (u32, u32, u32)) -> Option<u64> {
        for _ in 0..3 {
            let (upper, lower, check) = words();
            if upper == check {
                return self.sample((u64::from(upper) << 32) | u64::from(lower));
            }
        }
        None
    }

    pub fn sample(&mut self, ticks: u64) -> Option<u64> {
        let ns = ticks.checked_mul(10)?;
        if ns < self.last_ns {
            return None;
        }
        self.last_ns = ns;
        Some(ns)
    }
}
