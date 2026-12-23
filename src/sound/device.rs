//! The sound card. Everything to do with it happens on a thread of its own, so
//! that a missing, slow or vanishing device never holds up the game.

use super::{
    bank::Bank,
    mixer::{self, Message, Mixer, RATE},
};
use rodio::{DeviceSinkBuilder, Source, cpal};
use std::{
    num::NonZero,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    thread,
    time::Duration,
};

/// Between looks at the device, and before trying for one again.
const LOOK: Duration = Duration::from_millis(250);
const RETRY: Duration = Duration::from_secs(3);

/// The way to the loudspeakers. Sends never block.
pub struct Output {
    sender: SyncSender<Message>,
}

impl Output {
    pub fn start() -> Output {
        let (sender, receiver) = mixer::channel();
        // Failure to start a thread only means silence.
        let _ = thread::Builder::new()
            .name("salient-sound".into())
            .spawn(move || {
                let mixer = Arc::new(Mutex::new(Mixer::new(Bank::load_behind(), receiver)));
                hold_device(&mixer);
            });
        Output { sender }
    }

    pub fn send(&self, messages: impl IntoIterator<Item = Message>) {
        for message in messages {
            // A full queue means nothing is listening.
            let _ = self.sender.try_send(message);
        }
    }
}

fn lock(mixer: &Mutex<Mixer>) -> MutexGuard<'_, Mixer> {
    mixer
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keep a stream open on the default device, opening it again if it is lost.
fn hold_device(mixer: &Arc<Mutex<Mixer>>) {
    let mut complained = false;
    loop {
        let lost = Arc::new(AtomicBool::new(false));
        let noticed = lost.clone();
        let on_error = move |error: cpal::Error| {
            use cpal::ErrorKind as E;
            // A glitch or a change of route leaves the stream running.
            if !matches!(error.kind(), E::Xrun | E::RealtimeDenied | E::DeviceChanged) {
                noticed.store(true, Ordering::Relaxed);
            }
        };
        let opened = DeviceSinkBuilder::from_default_device()
            .and_then(|b| b.with_error_callback(on_error).open_sink_or_fallback());
        match opened {
            Ok(mut sink) => {
                sink.log_on_drop(false);
                complained = false;
                lock(mixer).discard();
                sink.mixer().add(Stream {
                    mixer: mixer.clone(),
                    buffer: [0.; BUFFER],
                    next: BUFFER,
                });
                while !lost.load(Ordering::Relaxed) {
                    thread::sleep(LOOK);
                }
            }
            Err(e) => {
                if !std::mem::replace(&mut complained, true) {
                    eprintln!("Salient: no sound: {e}");
                }
                lock(mixer).discard();
            }
        }
        thread::sleep(RETRY);
    }
}

const BUFFER: usize = 512;

/// The mixer as an endless source for the device.
struct Stream {
    mixer: Arc<Mutex<Mixer>>,
    buffer: [f32; BUFFER],
    next: usize,
}

impl Iterator for Stream {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.next == BUFFER {
            lock(&self.mixer).render(&mut self.buffer);
            self.next = 0;
        }
        let sample = self.buffer[self.next];
        self.next += 1;
        Some(sample)
    }
}

impl Source for Stream {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        NonZero::new(2).unwrap_or(NonZero::<u16>::MIN)
    }

    fn sample_rate(&self) -> NonZero<u32> {
        NonZero::new(RATE).unwrap_or(NonZero::<u32>::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
