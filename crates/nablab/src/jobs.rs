//! Meshing jobs (D-07): one job per expression row, restarted when its geometry inputs change.
//!
//! Native: each job runs on its own thread and is cancelled (between work steps) when superseded.
//! Web: jobs are time-sliced on the UI thread, a few milliseconds per frame, using the same incremental mesher.
//! The finished mesh stays on display until a newer one replaces it, so zooming never blanks a surface.

use std::collections::HashMap;
use std::sync::Arc;

use nablab_math::Plot;
use nablab_mesh::{
    CurveJob, CurveSettings, Domain, ImplicitJob, ImplicitSettings, RegionJob, RegionSettings,
    Step, SurfaceJob, SurfaceMesh, SurfaceSettings,
};

/// Mesher settings for one kind of plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeshSettings {
    /// Explicit and parametric surfaces (one (u, v) quadtree mesher).
    Surface(SurfaceSettings),
    Implicit(ImplicitSettings),
    Curve(CurveSettings),
    /// Inequality regions (D-75): boundary pieces + caps.
    Region(RegionSettings),
}

impl MeshSettings {
    /// Default settings for a plot, if it can be meshed.
    pub fn for_plot(plot: &Plot) -> Option<Self> {
        match plot {
            Plot::Explicit { .. } | Plot::ParametricSurface { .. } => {
                Some(Self::Surface(SurfaceSettings::default()))
            }
            Plot::Implicit { .. } => Some(Self::Implicit(ImplicitSettings::default())),
            Plot::ParametricCurve { .. } => Some(Self::Curve(CurveSettings::default())),
            Plot::Region { .. } => Some(Self::Region(RegionSettings::default())),
            _ => None,
        }
    }
}

/// Everything a mesh depends on. A new job starts whenever this changes.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshKey {
    pub plot: Plot,
    pub domain: Domain,
    pub settings: MeshSettings,
}

impl MeshKey {
    /// Whether this kind of plot is meshed (explicit surfaces from M3, implicit from M4, parametric from M5).
    pub fn supported(plot: &Plot) -> bool {
        MeshSettings::for_plot(plot).is_some()
    }
}

/// A running mesher of any kind.
enum Job {
    Surface(SurfaceJob),
    Implicit(ImplicitJob),
    Curve(CurveJob),
    Region(RegionJob),
}

impl Job {
    fn step(&mut self, budget: usize) -> Step {
        match self {
            Job::Surface(j) => j.step(budget),
            Job::Implicit(j) => j.step(budget),
            Job::Curve(j) => j.step(budget),
            Job::Region(j) => j.step(budget),
        }
    }
}

/// A finished mesh.
#[derive(Clone, Debug)]
pub struct Ready {
    /// Unique per mesh; the renderer re-uploads when it changes.
    pub generation: u64,
    pub key: MeshKey,
    pub mesh: Arc<SurfaceMesh>,
}

#[cfg(not(target_arch = "wasm32"))]
struct Running {
    key: MeshKey,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    rx: std::sync::mpsc::Receiver<SurfaceMesh>,
}

#[cfg(target_arch = "wasm32")]
struct Running {
    key: MeshKey,
    job: Option<Job>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Running {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Slot {
    running: Option<Running>,
    ready: Option<Ready>,
}

/// Evaluations per work step: a step takes well under a millisecond, so cancellation is prompt.
const STEP_EVALS: usize = 4_000;
/// Time budget per frame for web time-slicing.
#[cfg(target_arch = "wasm32")]
const FRAME_BUDGET_MS: f64 = 10.0;

#[derive(Default)]
pub struct MeshJobs {
    slots: HashMap<u64, Slot>,
    /// Values of integral rows (D-80), computed the same way.
    pub integrals: crate::integrals::IntegralJobs,
    /// Line integral rows' values and drawings (D-86), computed right away (they're quick).
    pub lines: crate::line_integrals::LineIntegrals,
    /// Surface integral rows' pieces and drawings (D-89); the pieces' values are integral jobs.
    pub surfaces: crate::surface_integrals::SurfaceIntegrals,
    /// While a slider moves (D-60): let a job for outdated inputs finish before starting one for the latest, so
    /// slow surfaces still update now and then instead of restarting every frame.
    pub finish_outdated: bool,
}

/// Mesh generations are unique for the whole app, not per [`MeshJobs`]: after opening a graph (fresh jobs, reused row
/// ids) a new mesh must never look like an old one already uploaded to the GPU.
static NEXT_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Starts the mesher for a key. Parametric ranges must already be resolved to finite bounds
/// (`scene::resolve_ranges`).
fn build_job(key: &MeshKey) -> Option<Job> {
    let finite = |(a, b): (Option<f64>, Option<f64>)| Some([a?, b?]);
    match (&key.plot, key.settings) {
        (Plot::Explicit { dep, expr }, MeshSettings::Surface(s)) => {
            SurfaceJob::explicit(*dep, expr, key.domain, s)
                .ok()
                .map(Job::Surface)
        }
        (
            Plot::ParametricSurface {
                params,
                comps,
                ranges,
            },
            MeshSettings::Surface(s),
        ) => {
            let uv = [finite(ranges[0])?, finite(ranges[1])?];
            SurfaceJob::parametric(comps, [&params[0], &params[1]], uv, key.domain, s)
                .ok()
                .map(Job::Surface)
        }
        (Plot::Implicit { f }, MeshSettings::Implicit(s)) => {
            ImplicitJob::new(f, key.domain, s).ok().map(Job::Implicit)
        }
        (
            Plot::ParametricCurve {
                param,
                comps,
                range,
            },
            MeshSettings::Curve(s),
        ) => CurveJob::new(comps, param, finite(*range)?, key.domain, s)
            .ok()
            .map(Job::Curve),
        (Plot::Region { bounds }, MeshSettings::Region(s)) => {
            RegionJob::new(bounds, key.domain, s).ok().map(Job::Region)
        }
        _ => None,
    }
}

impl MeshJobs {
    /// Brings jobs in line with what should be drawn: `wanted` lists (row id, key). Rows not listed are dropped.
    /// `repaint` is called (possibly from a worker thread) when a result is ready.
    pub fn update(
        &mut self,
        wanted: &[(u64, MeshKey)],
        repaint: &(impl Fn() + Send + Sync + Clone + 'static),
    ) {
        self.slots
            .retain(|id, _| wanted.iter().any(|(w, _)| w == id));
        for (id, key) in wanted {
            let slot = self.slots.entry(*id).or_default();
            let up_to_date = slot.ready.as_ref().is_some_and(|r| &r.key == key);
            let in_flight = slot.running.as_ref().is_some_and(|r| &r.key == key);
            if up_to_date {
                slot.running = None;
            } else if !in_flight && !(self.finish_outdated && slot.running.is_some()) {
                slot.running = Self::start(key, repaint);
            }
        }
        self.poll(repaint);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(
        key: &MeshKey,
        repaint: &(impl Fn() + Send + Sync + Clone + 'static),
    ) -> Option<Running> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let mut job = build_job(key)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let flag = cancel.clone();
        let repaint = repaint.clone();
        let spawned = std::thread::Builder::new()
            .name("nablab-mesh".into())
            .spawn(move || {
                loop {
                    if flag.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Step::Done(m) = job.step(STEP_EVALS) {
                        if tx.send(*m).is_ok() {
                            repaint();
                        }
                        return;
                    }
                }
            });
        if let Err(e) = spawned {
            log::error!("could not start meshing thread: {e}");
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
        key: &MeshKey,
        _repaint: &(impl Fn() + Send + Sync + Clone + 'static),
    ) -> Option<Running> {
        Some(Running {
            key: key.clone(),
            job: Some(build_job(key)?),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn poll(&mut self, _repaint: &(impl Fn() + Send + Sync + Clone + 'static)) {
        for slot in self.slots.values_mut() {
            let done = slot.running.as_ref().and_then(|r| r.rx.try_recv().ok());
            if let Some(mesh) = done
                && let Some(r) = slot.running.take()
            {
                slot.ready = Some(Ready {
                    generation: next_generation(),
                    key: r.key.clone(),
                    mesh: Arc::new(mesh),
                });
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
            let Some(job) = r.job.as_mut() else {
                continue;
            };
            let mut finished = None;
            while start.elapsed().as_secs_f64() * 1000.0 < FRAME_BUDGET_MS {
                if let Step::Done(m) = job.step(STEP_EVALS) {
                    finished = Some(*m);
                    break;
                }
            }
            match finished {
                Some(mesh) => {
                    let key = r.key.clone();
                    slot.running = None;
                    slot.ready = Some(Ready {
                        generation: next_generation(),
                        key,
                        mesh: Arc::new(mesh),
                    });
                }
                None => busy = true,
            }
        }
        if busy {
            repaint();
        }
    }

    /// The latest finished mesh for a row (possibly for older inputs while a new one is computed).
    pub fn ready(&self, id: u64) -> Option<&Ready> {
        self.slots.get(&id).and_then(|s| s.ready.as_ref())
    }

    /// Whether a newer mesh is being computed for this row.
    pub fn busy(&self, id: u64) -> bool {
        self.slots.get(&id).is_some_and(|s| s.running.is_some())
    }

    /// Whether the running job for this row is for `key`.
    #[cfg(test)]
    fn running_key(&self, id: u64) -> Option<&MeshKey> {
        self.slots.get(&id)?.running.as_ref().map(|r| &r.key)
    }

    /// Blocks until all running jobs finish (tests only; native).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait_all(&mut self, repaint: &(impl Fn() + Send + Sync + Clone + 'static)) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while (self.slots.values().any(|s| s.running.is_some()) || self.integrals.busy())
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
            self.poll(repaint);
            self.integrals.poll_now();
        }
    }
}

#[cfg(test)]
mod tests {
    // REQ: D-07, UI-8
    use super::*;
    use nablab_math::{classify, parse_statement};

    fn key(src: &str, h: f64) -> MeshKey {
        let plot = classify(&parse_statement(src).unwrap()).unwrap();
        MeshKey {
            settings: MeshSettings::for_plot(&plot)
                .unwrap_or(MeshSettings::Surface(SurfaceSettings::default())),
            plot,
            domain: Domain::new([[-h, h]; 3]),
        }
    }

    fn noop() -> impl Fn() + Send + Sync + Clone + 'static {
        || {}
    }

    #[test]
    fn a_moving_slider_lets_the_running_job_finish() {
        // REQ: D-60
        let mut jobs = MeshJobs {
            finish_outdated: true,
            ..Default::default()
        };
        let slow = |a: f64| key(&format!("z = sin({a} x y) + cos(7x) sin(9y)"), 10.0);
        jobs.update(&[(1, slow(1.0))], &noop());
        jobs.update(&[(1, slow(1.1))], &noop());
        // Still working on the first value (unless it already finished and the latest started).
        if jobs.busy(1) && jobs.ready(1).is_none() {
            assert_eq!(jobs.running_key(1), Some(&slow(1.0)));
        }
        jobs.wait_all(&noop());
        jobs.update(&[(1, slow(1.1))], &noop());
        jobs.wait_all(&noop());
        assert_eq!(jobs.ready(1).map(|r| &r.key), Some(&slow(1.1)));
        // Without a slider moving, the newest inputs replace the running job at once.
        jobs.finish_outdated = false;
        jobs.update(&[(1, slow(1.2))], &noop());
        jobs.update(&[(1, slow(1.3))], &noop());
        assert_eq!(jobs.running_key(1), Some(&slow(1.3)));
    }

    #[test]
    fn job_produces_mesh_and_is_reused_while_inputs_match() {
        let mut jobs = MeshJobs::default();
        let k = key("z = x y / 10", 10.0);
        jobs.update(&[(1, k.clone())], &noop());
        assert!(jobs.busy(1));
        jobs.wait_all(&noop());
        let g = jobs.ready(1).unwrap().generation;
        assert!(!jobs.ready(1).unwrap().mesh.is_empty());
        jobs.update(&[(1, k.clone())], &noop());
        assert!(!jobs.busy(1), "no new job for the same inputs");
        assert_eq!(jobs.ready(1).unwrap().generation, g);
    }

    #[test]
    fn generations_stay_unique_across_fresh_job_sets() {
        // Opening a graph replaces the jobs while row ids repeat: the GPU must not mistake the new mesh for the old.
        let mut a = MeshJobs::default();
        a.update(&[(0, key("z = x", 10.0))], &noop());
        a.wait_all(&noop());
        let mut b = MeshJobs::default();
        b.update(&[(0, key("z = y", 10.0))], &noop());
        b.wait_all(&noop());
        assert_ne!(
            a.ready(0).unwrap().generation,
            b.ready(0).unwrap().generation
        );
    }

    #[test]
    fn changed_inputs_restart_and_keep_old_mesh_meanwhile() {
        let mut jobs = MeshJobs::default();
        jobs.update(&[(1, key("z = x", 10.0))], &noop());
        jobs.wait_all(&noop());
        let first = jobs.ready(1).unwrap().generation;
        // Zoom: same expression, new domain.
        jobs.update(&[(1, key("z = x", 5.0))], &noop());
        assert!(jobs.busy(1));
        assert_eq!(
            jobs.ready(1).unwrap().generation,
            first,
            "old mesh still shown"
        );
        jobs.wait_all(&noop());
        let r = jobs.ready(1).unwrap();
        assert!(r.generation > first);
        assert_eq!(r.key.domain.ranges[0], [-5.0, 5.0]);
    }

    #[test]
    fn rapid_changes_cancel_superseded_jobs_and_rows_can_be_dropped() {
        let mut jobs = MeshJobs::default();
        for h in 1..30 {
            jobs.update(&[(7, key("z = sin(5x) cos(5y)", f64::from(h)))], &noop());
        }
        jobs.wait_all(&noop());
        assert_eq!(jobs.ready(7).unwrap().key.domain.ranges[0], [-29.0, 29.0]);
        jobs.update(&[], &noop());
        assert!(jobs.ready(7).is_none());
    }

    #[test]
    fn repaint_is_requested_when_done() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let repaint = move || {
            c.fetch_add(1, Ordering::Relaxed);
        };
        let mut jobs = MeshJobs::default();
        jobs.update(&[(1, key("z = x^2", 3.0))], &repaint);
        jobs.wait_all(&repaint);
        assert!(count.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn implicit_surfaces_are_meshed_too() {
        // REQ: IN-4, IN-5 (M4)
        let mut jobs = MeshJobs::default();
        jobs.update(&[(1, key("x^2 + y^2 + z^2 = 1", 3.0))], &noop());
        assert!(jobs.busy(1));
        jobs.wait_all(&noop());
        assert!(!jobs.ready(1).unwrap().mesh.is_empty());
    }

    #[test]
    fn regions_are_meshed() {
        // REQ: IN-10, D-75 — an inequality region: shell + caps in one mesh.
        let mut jobs = MeshJobs::default();
        jobs.update(&[(1, key("0 <= z <= 4 - x^2 - y^2", 3.0))], &noop());
        jobs.wait_all(&noop());
        let m = &jobs.ready(1).unwrap().mesh;
        assert!(!m.is_empty());
        // The cap where the box's top (z = 3) cuts the solid.
        assert!(
            m.world_triangles()
                .any(|t| t.iter().all(|p| (p[2] - 3.0).abs() < 1e-9))
        );
    }

    #[test]
    fn curves_and_parametric_surfaces_are_meshed() {
        // REQ: IN-3 (M5)
        let mut jobs = MeshJobs::default();
        jobs.update(
            &[
                (1, key("(cos(t), sin(t), t)", 3.0)),
                (2, key("(u, v, u v)", 3.0)),
            ],
            &noop(),
        );
        jobs.wait_all(&noop());
        assert!(!jobs.ready(1).unwrap().mesh.lines.is_empty());
        assert!(!jobs.ready(2).unwrap().mesh.is_empty());
    }

    #[test]
    fn unsupported_plots_start_no_job() {
        let point = "(1, 2, 3)";
        assert!(!MeshKey::supported(
            &classify(&parse_statement(point).unwrap()).unwrap()
        ));
        let mut jobs = MeshJobs::default();
        jobs.update(&[(1, key(point, 3.0))], &noop());
        assert!(!jobs.busy(1));
        assert!(jobs.ready(1).is_none());
        // A parametric surface with an unresolved (open) range is not started either.
        jobs.update(&[(2, key("r = 2 + cos(theta)", 3.0))], &noop());
        assert!(!jobs.busy(2));
    }
}
