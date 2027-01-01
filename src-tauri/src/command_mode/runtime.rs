use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Lock-free Command Mode deadline.
///
/// `deadline_ms` is milliseconds since `start`; `0` means inactive. A single
/// atomic makes entering, extending, expiring, and deactivating race-free.
pub struct CommandModeRuntime {
    start: Instant,
    start_epoch_ms: u64,
    timeout_ms: u64,
    deadline_ms: AtomicU64,
}

impl CommandModeRuntime {
    pub fn new(timeout_ms: u64) -> Self {
        let start = Instant::now();
        let start_epoch_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);

        Self {
            start,
            start_epoch_ms,
            timeout_ms,
            deadline_ms: AtomicU64::new(0),
        }
    }

    pub fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    pub fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    pub fn is_active(&self) -> bool {
        let deadline = self.deadline_ms.load(Ordering::Acquire);
        deadline != 0 && deadline > self.now_ms()
    }

    /// Enters Command Mode if inactive (or already expired). Returns the epoch
    /// expiry timestamp in milliseconds when the transition succeeds.
    pub fn try_enter(&self) -> Option<u64> {
        let now = self.now_ms();
        let new_deadline = now.saturating_add(self.timeout_ms);
        let mut current = self.deadline_ms.load(Ordering::Acquire);

        loop {
            if current != 0 && current > now {
                return None;
            }
            match self.deadline_ms.compare_exchange_weak(
                current,
                new_deadline,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(self.start_epoch_ms.saturating_add(new_deadline)),
                Err(actual) => current = actual,
            }
        }
    }

    /// Resets the inactivity deadline if Command Mode is still active.
    pub fn extend_if_active(&self) -> Option<u64> {
        let now = self.now_ms();
        let new_deadline = now.saturating_add(self.timeout_ms);
        let mut current = self.deadline_ms.load(Ordering::Acquire);

        loop {
            if current == 0 || current <= now {
                return None;
            }
            match self.deadline_ms.compare_exchange_weak(
                current,
                new_deadline,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(self.start_epoch_ms.saturating_add(new_deadline)),
                Err(actual) => current = actual,
            }
        }
    }

    /// Resets the inactivity deadline to `now_ms + timeout` if Command Mode is
    /// still active. Returns the new epoch expiry timestamp in milliseconds.
    pub fn reset_deadline(&self, now_ms: u64) -> Option<u64> {
        let new_deadline = now_ms.saturating_add(self.timeout_ms);
        let mut current = self.deadline_ms.load(Ordering::Acquire);

        loop {
            if current == 0 || current <= now_ms {
                return None;
            }
            match self.deadline_ms.compare_exchange_weak(
                current,
                new_deadline,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(self.start_epoch_ms.saturating_add(new_deadline)),
                Err(actual) => current = actual,
            }
        }
    }

    /// Clears the deadline if it has elapsed. Returns true only for the caller
    /// that actually performed the active -> inactive transition.
    pub fn expire_if_due(&self) -> bool {
        let now = self.now_ms();
        let current = self.deadline_ms.load(Ordering::Acquire);
        if current != 0 && now >= current {
            return self
                .deadline_ms
                .compare_exchange(current, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok();
        }
        false
    }

    /// Force-deactivates Command Mode. Returns true if it was active.
    pub fn deactivate(&self) -> bool {
        self.deadline_ms.swap(0, Ordering::AcqRel) != 0
    }
}
