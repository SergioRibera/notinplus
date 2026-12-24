//! "Something changed" for state kept outside the interface: whoever
//! changes it beats the pulse, views that listen render again.

use std::sync::{Mutex, PoisonError};

use freya::prelude::*;

/// Wakes everyone listening each time it beats.
#[derive(Debug, Default)]
pub struct Pulse(Mutex<Vec<flume::Sender<()>>>);

impl Pulse {
    #[must_use]
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    fn listeners(&self) -> std::sync::MutexGuard<'_, Vec<flume::Sender<()>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Fires once per beat until it is dropped.
    pub fn listen(&self) -> flume::Receiver<()> {
        let (tx, rx) = flume::unbounded();
        self.listeners().push(tx);
        rx
    }

    pub fn beat(&self) {
        self.listeners().retain(|tx| tx.send(()).is_ok());
    }
}

/// Render the component again on every beat of `pulse`. Returns how many
/// it saw, to hand to memos and children.
pub fn use_pulse(pulse: &'static Pulse) -> u64 {
    let beats = use_state(|| 0_u64);
    use_hook(move || {
        let mut beats = beats;
        let rx = pulse.listen();
        spawn(async move {
            while rx.recv_async().await.is_ok() {
                rx.drain().for_each(drop);
                *beats.write() += 1;
            }
        });
    });
    *beats.read()
}
