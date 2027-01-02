//! The AI jobs the Fusion page starts: stopping one, and saying how far along it is.
//! Progress comes from what is already on disk (the frames Blender has written), so
//! asking costs the agent nothing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

#[derive(Default)]
struct Job {
    stop: Arc<AtomicBool>,
    phase: &'static str,
    frames: Option<PathBuf>,
    blend: Option<PathBuf>,
    total: u32,
    item: u32,
    items: u32,
}

static JOBS: LazyLock<Mutex<HashMap<String, Job>>> = LazyLock::new(Default::default);
thread_local!(static MINE: RefCell<Option<(String, Arc<AtomicBool>)>> = const { RefCell::new(None) });

fn jobs() -> std::sync::MutexGuard<'static, HashMap<String, Job>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

/// True on a thread doing Fusion work that has been stopped. Always false elsewhere.
pub(crate) fn stopped() -> bool {
    MINE.with(|m| m.borrow().as_ref().is_some_and(|(_, f)| f.load(Ordering::SeqCst)))
}

fn update(change: impl FnOnce(&mut Job)) {
    MINE.with(|m| {
        if let Some((id, _)) = m.borrow().as_ref() {
            if let Some(job) = jobs().get_mut(id) {
                change(job);
            }
        }
    })
}

pub(crate) fn phase(name: &'static str) {
    update(|j| {
        j.phase = name;
        j.frames = None;
        j.blend = None;
    })
}

/// The agent is at work on a render of `total` frames that will appear in `frames`.
pub(crate) fn rendering(frames: PathBuf, blend: PathBuf, total: u32) {
    update(|j| {
        j.phase = "agent";
        j.frames = Some(frames);
        j.blend = Some(blend);
        j.total = total;
    })
}

/// Which animation of a run of several is being made.
pub(crate) fn item(item: u32, items: u32) {
    update(|j| {
        j.item = item;
        j.items = items;
    })
}

/// `off_main`, for a job that can be stopped and asked about.
pub(crate) async fn job<T: Send + 'static>(
    id: Option<String>,
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let Some(id) = id else { return crate::off_main(f).await };
    let flag = {
        let mut all = jobs();
        let job = all.entry(id.clone()).or_default();
        job.phase = "start";
        job.stop.clone()
    };
    crate::off_main(move || {
        MINE.with(|m| *m.borrow_mut() = Some((id.clone(), flag)));
        let r = f();
        MINE.with(|m| *m.borrow_mut() = None);
        jobs().remove(&id);
        r
    })
    .await
}

#[tauri::command]
pub fn fusion_stop(job: String) {
    jobs().entry(job).or_default().stop.store(true, Ordering::SeqCst);
}

#[derive(serde::Serialize)]
pub struct Progress {
    phase: &'static str,
    done: u32,
    total: u32,
    item: u32,
    items: u32,
}

#[tauri::command]
pub fn fusion_progress() -> HashMap<String, Progress> {
    jobs()
        .iter()
        .map(|(id, j)| {
            let done = j
                .frames
                .as_ref()
                .and_then(|d| std::fs::read_dir(d).ok())
                .map(|d| {
                    d.flatten()
                        .filter(|e| {
                            let n = e.file_name();
                            let n = n.to_string_lossy();
                            n.starts_with("frame_") && n.ends_with(".png")
                        })
                        .count() as u32
                })
                .unwrap_or(0);
            let phase = match j.phase {
                "agent" if done > 0 => "render",
                "agent" if j.blend.as_ref().is_some_and(|b| b.exists()) => "setup",
                "agent" => "build",
                other => other,
            };
            (id.clone(), Progress { phase, done, total: j.total, item: j.item, items: j.items })
        })
        .collect()
}
