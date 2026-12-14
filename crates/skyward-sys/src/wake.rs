//! Wake locks for programs using the recovery's own suspend loop.
//! Never start a suspend while an acquired lock is outstanding.

use std::sync::{Condvar, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};

static HELD: Mutex<usize> = Mutex::new(0);
static RELEASED: Condvar = Condvar::new();

pub struct Lock(AtomicBool);

impl Lock {
    pub fn acquire() -> Self {
        *HELD.lock().unwrap() += 1;
        Self(AtomicBool::new(true))
    }

    pub fn release(&self) {
        if self.0.swap(false, Ordering::AcqRel) {
            let mut held = HELD.lock().unwrap();
            *held -= 1;
            if *held == 0 {
                RELEASED.notify_all();
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        self.release();
    }
}

pub fn held() -> bool {
    *HELD.lock().unwrap() != 0
}

/// Serialize the final wakeup-count check and suspend with acquisition.
/// The caller checks the UI's permission again after waiting.
#[cfg(any(target_os = "android", test))]
pub(crate) fn while_idle<T>(sleep: impl FnOnce() -> T) -> T {
    let _guard = RELEASED.wait_while(HELD.lock().unwrap(), |held| *held != 0).unwrap();
    sleep()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_waits_for_the_last_holder_even_if_one_releases_twice() {
        let one = Lock::acquire();
        let two = Lock::acquire();
        one.release();
        one.release();
        assert!(held());
        let sleeper = std::thread::spawn(|| while_idle(|| 42));
        drop(two);
        assert_eq!(sleeper.join().unwrap(), 42);
        assert!(!held());
    }
}
