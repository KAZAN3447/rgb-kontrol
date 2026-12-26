//! Tek bir aygıta yazan iş parçacığı. Aygıt yavaşsa aradaki kareler atlanır, kuyruk birikmez.

use crate::color::Color;
use crate::layout::{Drive, pick_mode};
use crate::openrgb::*;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const LIVE: Duration = Duration::from_millis(33);
/// RAM, SMBus'ı sıcaklık sensörleriyle paylaşır; hattı doldurma.
const DRAM: Duration = Duration::from_millis(80);
const NO_ACK_LIVE: Duration = Duration::from_millis(40);
const NO_ACK_DRAM: Duration = Duration::from_millis(150);
const STILL_DEBOUNCE: Duration = Duration::from_millis(600);
const ERROR_BACKOFF: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Inbox {
    want: Option<Vec<Color>>, // None: aygıta dokunma
    force: bool,
    fresh: bool,
    stop: bool,
}

type Shared = Arc<(Mutex<Inbox>, Condvar)>;

pub struct Worker {
    shared: Shared,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn new(backend: Arc<dyn Backend>, dev: Device) -> Worker {
        let shared = Shared::default();
        let s = shared.clone();
        let thread = thread::spawn(move || Loop::new(backend, dev, s).run());
        Worker { shared, thread: Some(thread) }
    }

    pub fn set(&self, want: Option<Vec<Color>>, force: bool) {
        let mut i = self.shared.0.lock().unwrap();
        i.want = want;
        i.force |= force;
        i.fresh = true;
        self.shared.1.notify_one();
    }

    pub fn signal_stop(&self) {
        self.shared.0.lock().unwrap().stop = true;
        self.shared.1.notify_one();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.signal_stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Loop {
    backend: Arc<dyn Backend>,
    dev: Device,
    mode: usize,
    drive: Drive,
    interval: Duration,
    shared: Shared,
}

impl Loop {
    fn new(backend: Arc<dyn Backend>, dev: Device, shared: Shared) -> Loop {
        let (mode, drive) = pick_mode(&dev);
        let interval = match (backend.has_acks(dev.id), dev.kind == TYPE_DRAM) {
            (true, true) => DRAM,
            (true, false) => LIVE,
            (false, true) => NO_ACK_DRAM,
            (false, false) => NO_ACK_LIVE,
        };
        Loop { backend, dev, mode, drive, interval, shared }
    }

    /// Yeni istek gelene kadar bekler; None durma isteğidir.
    fn next(&self) -> Option<(Option<Vec<Color>>, bool)> {
        let g = self.shared.0.lock().unwrap();
        let mut g = self.shared.1.wait_while(g, |i| !i.fresh && !i.stop).unwrap();
        if g.stop {
            return None;
        }
        g.fresh = false;
        Some((g.want.clone(), std::mem::take(&mut g.force)))
    }

    /// Süre dolunca true, durma isteği gelirse false.
    fn sleep(&self, d: Duration) -> bool {
        let g = self.shared.0.lock().unwrap();
        let (g, _) = self.shared.1.wait_timeout_while(g, d, |i| !i.stop).unwrap();
        !g.stop
    }

    fn run(self) {
        if self.drive == Drive::None {
            return;
        }
        let mut sent: Option<Vec<Color>> = None;
        while let Some((mut want, mut force)) = self.next() {
            if self.drive == Drive::Still && (force || want != sent) {
                // Kaydırıcı sürüklenirken art arda yazma; renk durulunca bir kez yaz.
                loop {
                    if !self.sleep(STILL_DEBOUNCE) {
                        return;
                    }
                    let mut g = self.shared.0.lock().unwrap();
                    force |= std::mem::take(&mut g.force);
                    if g.want == want {
                        break;
                    }
                    want = g.want.clone();
                }
            }
            if want == sent && !(force && want.is_some()) {
                continue;
            }
            let start = Instant::now();
            let res = match &want {
                Some(c) => self.apply(c, force || sent.is_none()),
                None => self.release(),
            };
            match res {
                Ok(()) => sent = want,
                Err(Error::Closed) => return,
                Err(e) => {
                    crate::log(format!("{}: {e}", self.dev.name));
                    sent = None;
                    if !self.sleep(ERROR_BACKOFF) {
                        return;
                    }
                    let mut g = self.shared.0.lock().unwrap();
                    g.fresh = true;
                    continue;
                }
            }
            if !self.sleep(self.interval.saturating_sub(start.elapsed())) {
                return;
            }
        }
    }

    fn apply(&self, c: &[Color], set_mode: bool) -> Result<()> {
        let mut m = self.dev.modes[self.mode].clone();
        if m.flags & FLAG_BRIGHTNESS != 0 {
            m.brightness = m.brightness_max;
        }
        if m.flags & FLAG_PER_LED == 0 {
            m.color_mode = COLORS_MODE_SPECIFIC;
            let n = m.colors.len().max(m.colors_min as usize).max(1);
            m.colors = vec![c.iter().copied().max_by_key(|c| c.sum()).unwrap_or_default(); n];
            return self.backend.update_mode(self.dev.id, self.mode, &m);
        }
        m.color_mode = COLORS_PER_LED;
        if set_mode {
            self.backend.update_mode(self.dev.id, self.mode, &m)?;
        }
        self.backend.update_leds(self.dev.id, c)
    }

    /// Aygıtı uygulama ona dokunmadan önceki moduna döndürür.
    fn release(&self) -> Result<()> {
        match self.dev.modes.get(self.dev.active_mode as usize) {
            Some(m) if self.dev.active_mode as usize != self.mode => {
                self.backend.update_mode(self.dev.id, self.dev.active_mode as usize, m)
            }
            _ => Ok(()),
        }
    }
}
