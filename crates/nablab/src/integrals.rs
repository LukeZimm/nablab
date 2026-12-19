//! Values of `integrate f over <region>` rows (D-80), computed like meshes (D-07): on a thread per row natively,
//! time-sliced on the web; the last value stays shown while a newer one is computed.

use std::collections::HashMap;

use nablab_math::Expr;
use nablab_mesh::integrate::{Estimate, IntegralJob};

/// Everything an integral's value depends on.
#[derive(Clone, Debug, PartialEq)]
pub struct IntegralKey {
    pub integrand: Expr,
    /// The region: where every level is ≤ 0.
    pub levels: Vec<Expr>,
    pub double: bool,
    pub ranges: [[f64; 2]; 3],
}

/// A finished value, or why there is none.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Done(Estimate),
    Failed(String),
}

#[cfg(not(target_arch = "wasm32"))]
struct Running {
    key: IntegralKey,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    rx: std::sync::mpsc::Receiver<Value>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Running {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(target_arch = "wasm32")]
struct Running {
    key: IntegralKey,
    job: IntegralJob,
}

#[derive(Default)]
struct Slot {
    running: Option<Running>,
    ready: Option<(IntegralKey, Value)>,
}

/// Evaluations per work step.
const STEP_EVALS: usize = 20_000;
#[cfg(target_arch = "wasm32")]
const FRAME_BUDGET_MS: f64 = 6.0;

#[derive(Default)]
pub struct IntegralJobs {
    slots: HashMap<u64, Slot>,
}

impl IntegralJobs {
    /// Brings jobs in line with the integral rows: `wanted` lists (row id, key); other rows are dropped.
    pub fn update(
        &mut self,
        wanted: &[(u64, IntegralKey)],
        repaint: &(impl Fn() + Send + Sync + Clone + 'static),
    ) {
        self.slots
            .retain(|id, _| wanted.iter().any(|(w, _)| w == id));
        for (id, key) in wanted {
            let slot = self.slots.entry(*id).or_default();
            if slot.ready.as_ref().is_some_and(|(k, _)| k == key) {
                slot.running = None;
            } else if !slot.running.as_ref().is_some_and(|r| &r.key == key) {
                slot.running = None;
                match IntegralJob::new(&key.integrand, &key.levels, key.double, key.ranges) {
                    Ok(job) => slot.running = start(key, job, repaint),
                    Err(e) => slot.ready = Some((key.clone(), Value::Failed(e.to_string()))),
                }
            }
        }
        self.poll(repaint);
    }

    /// The latest value for a row (possibly for older inputs), and whether a newer one is being computed.
    pub fn value(&self, id: u64) -> (Option<&Value>, bool) {
        match self.slots.get(&id) {
            Some(s) => (s.ready.as_ref().map(|(_, v)| v), s.running.is_some()),
            None => (None, false),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn poll(&mut self, _repaint: &(impl Fn() + Send + Sync + Clone + 'static)) {
        use std::sync::mpsc::TryRecvError;
        for slot in self.slots.values_mut() {
            let done = slot.running.as_ref().and_then(|r| match r.rx.try_recv() {
                Ok(v) => Some(v),
                Err(TryRecvError::Empty) => None,
                // The thread stopped without a value: don't show "computing…" forever.
                Err(TryRecvError::Disconnected) => {
                    Some(Value::Failed("the computation stopped unexpectedly".into()))
                }
            });
            if let Some(v) = done
                && let Some(r) = slot.running.take()
            {
                slot.ready = Some((r.key.clone(), v));
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn poll(&mut self, repaint: &(impl Fn() + Send + Sync + Clone + 'static)) {
        let start = web_time::Instant::now();
        let mut busy = false;
        for slot in self.slots.values_mut() {
            let Some(r) = slot.running.as_mut() else {
                continue;
            };
            let mut finished = None;
            while start.elapsed().as_secs_f64() * 1000.0 < FRAME_BUDGET_MS {
                if let Some(e) = r.job.step(STEP_EVALS) {
                    finished = Some(e);
                    break;
                }
            }
            match finished {
                Some(e) => {
                    let key = r.key.clone();
                    slot.running = None;
                    slot.ready = Some((key, Value::Done(e)));
                }
                None => busy = true,
            }
        }
        if busy {
            repaint();
        }
    }

    pub fn busy(&self) -> bool {
        self.slots.values().any(|s| s.running.is_some())
    }

    /// Polls once (tests: waiting for results).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn poll_now(&mut self) {
        self.poll(&|| {});
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn start(
    key: &IntegralKey,
    mut job: IntegralJob,
    repaint: &(impl Fn() + Send + Sync + Clone + 'static),
) -> Option<Running> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let flag = cancel.clone();
    let repaint = repaint.clone();
    let spawned = std::thread::Builder::new()
        .name("nablab-integral".into())
        .spawn(move || {
            loop {
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(e) = job.step(STEP_EVALS) {
                    if tx.send(Value::Done(e)).is_ok() {
                        repaint();
                    }
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        log::error!("could not start integral thread: {e}");
        return None;
    }
    Some(Running {
        key: key.clone(),
        cancel,
        rx,
    })
}

#[cfg(target_arch = "wasm32")]
fn start(
    key: &IntegralKey,
    job: IntegralJob,
    _repaint: &(impl Fn() + Send + Sync + Clone + 'static),
) -> Option<Running> {
    Some(Running {
        key: key.clone(),
        job,
    })
}
