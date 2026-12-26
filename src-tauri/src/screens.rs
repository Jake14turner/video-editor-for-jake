//! The second screen: a second window showing the same app, placed by the
//! user's settings, plus the locks that stop one program (editor, scripting)
//! being open in both windows at once.

use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const MAIN: &str = "main";
const SIDE: &str = "side";

/* ---------- where the windows go ---------- */

#[derive(Serialize)]
pub struct Screen {
    id: String,
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    primary: bool,
}

#[derive(Serialize)]
pub struct Screens {
    list: Vec<Screen>,
    /// Saved choices. "" means automatic.
    main: String,
    side: String,
    /// What those choices come to with the screens plugged in now.
    main_now: Option<String>,
    side_now: Option<String>,
}

fn id(m: &Monitor) -> String {
    m.name().cloned().unwrap_or_else(|| format!("{},{}", m.position().x, m.position().y))
}

/// Picks the screens for (main window, second window). The automatic second
/// screen is the nearest vertical one to the left of the main screen.
/// Each entry of `all` is (id, x, width, height).
fn pick(all: &[(String, i32, u32, u32)], primary: &str, main: &str, side: &str) -> (Option<usize>, Option<usize>) {
    let at = |id: &str| all.iter().position(|m| m.0 == id);
    let main = at(main).or_else(|| at(primary)).or(if all.is_empty() { None } else { Some(0) });
    let Some(m) = main else { return (None, None) };
    if side == "off" {
        return (main, None);
    }
    let auto = || {
        (0..all.len())
            .filter(|&i| i != m && all[i].3 > all[i].2 && all[i].1 < all[m].1)
            .max_by_key(|&i| all[i].1)
    };
    (main, at(side).filter(|&i| i != m).or_else(auto))
}

fn saved(app: &AppHandle) -> (String, String) {
    let all = crate::projects::prefs_load(app.clone()).unwrap_or_default();
    let get = |k: &str| all.get(k).cloned().unwrap_or_default();
    (get("screenMain"), get("screenSide"))
}

fn chosen(app: &AppHandle) -> (Vec<Monitor>, Option<usize>, Option<usize>) {
    let all = app.available_monitors().unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten().map(|m| id(&m)).unwrap_or_default();
    let flat: Vec<_> = all.iter().map(|m| (id(m), m.position().x, m.size().width, m.size().height)).collect();
    let (main, side) = saved(app);
    let (main, side) = pick(&flat, &primary, &main, &side);
    (all, main, side)
}

/// Maximises a window on a screen, leaving it alone if it's already there.
fn place(w: &WebviewWindow, m: &Monitor) {
    if w.current_monitor().ok().flatten().is_some_and(|c| id(&c) == id(m)) && w.is_maximized().unwrap_or(false) {
        return;
    }
    let (p, s) = (m.position(), m.size());
    let _ = w.unmaximize();
    let _ = w.set_position(PhysicalPosition::new(p.x + s.width as i32 / 10, p.y + s.height as i32 / 10));
    let _ = w.set_size(PhysicalSize::new(s.width * 7 / 10, s.height * 7 / 10));
    let _ = w.maximize();
}

/// Puts both windows where the settings say, opening or closing the second one.
pub fn apply(app: &AppHandle) -> Result<(), String> {
    let (all, main, side) = chosen(app);
    if let (Some(w), Some(i)) = (app.get_webview_window(MAIN), main) {
        place(&w, &all[i]);
    }
    let existing = app.get_webview_window(SIDE);
    let Some(i) = side else {
        if let Some(w) = existing {
            w.close().map_err(|e| e.to_string())?;
        }
        return Ok(());
    };
    let w = match existing {
        Some(w) => w,
        None => {
            let url = app
                .config()
                .app
                .windows
                .first()
                .map(|w| w.url.clone())
                .unwrap_or_else(|| WebviewUrl::App("index.html".into()));
            WebviewWindowBuilder::new(app, SIDE, url)
                .title("Lit Studio")
                .min_inner_size(700.0, 600.0)
                .disable_drag_drop_handler()
                .visible(false)
                .build()
                .map_err(|e| format!("Couldn't open the second screen: {}", e))?
        }
    };
    place(&w, &all[i]);
    w.show().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn screens_get(app: AppHandle) -> Result<Screens, String> {
    let (all, main_now, side_now) = chosen(&app);
    let primary = app.primary_monitor().ok().flatten().map(|m| id(&m)).unwrap_or_default();
    let (main, side) = saved(&app);
    Ok(Screens {
        main_now: main_now.map(|i| id(&all[i])),
        side_now: side_now.map(|i| id(&all[i])),
        list: all
            .iter()
            .map(|m| Screen {
                id: id(m),
                width: m.size().width,
                height: m.size().height,
                x: m.position().x,
                y: m.position().y,
                primary: id(m) == primary,
            })
            .collect(),
        main,
        side,
    })
}

// Async: building a window from a blocking command deadlocks on Windows.
#[tauri::command]
pub async fn screens_set(app: AppHandle, main: String, side: String) -> Result<(), String> {
    crate::projects::prefs_set(app.clone(), "screenMain".into(), main)?;
    crate::projects::prefs_set(app.clone(), "screenSide".into(), side)?;
    apply(&app)
}

/* ---------- one window per program ---------- */

struct Lock {
    owner: String,
    /// False once the owner has left the program; it can then be taken over.
    active: bool,
}

static LOCKS: Mutex<BTreeMap<String, Lock>> = Mutex::new(BTreeMap::new());

fn locks() -> MutexGuard<'static, BTreeMap<String, Lock>> {
    LOCKS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ok(previous owner to notify, if it was taken over), or Err if it's in use.
fn claim(locks: &mut BTreeMap<String, Lock>, who: &str, what: &str) -> Result<Option<String>, ()> {
    let before = match locks.get(what) {
        Some(l) if l.owner != who && l.active => return Err(()),
        Some(l) if l.owner != who => Some(l.owner.clone()),
        _ => None,
    };
    locks.insert(what.to_string(), Lock { owner: who.to_string(), active: true });
    Ok(before)
}

/// The programs the other window is using.
fn taken_from(who: &str) -> Vec<String> {
    locks().iter().filter(|(_, l)| l.owner != who && l.active).map(|(k, _)| k.clone()).collect()
}

fn call(app: &AppHandle, window: &str, function: &str, arg: impl Serialize) {
    if let (Some(w), Ok(arg)) = (app.get_webview_window(window), serde_json::to_string(&arg)) {
        let _ = w.eval(format!("window.{0}&&window.{0}({1})", function, arg));
    }
}

fn tell_all(app: &AppHandle) {
    for label in app.webview_windows().keys() {
        call(app, label, "__appLocks", taken_from(label));
    }
}

#[tauri::command]
pub fn app_claim(window: WebviewWindow, what: String) -> bool {
    let result = claim(&mut locks(), window.label(), &what);
    let Ok(before) = result else { return false };
    let app = window.app_handle();
    if let Some(before) = before {
        call(app, &before, "__appTaken", &what);
    }
    tell_all(app);
    true
}

#[tauri::command]
pub fn app_release(window: WebviewWindow, what: String) {
    if let Some(l) = locks().get_mut(&what).filter(|l| l.owner == window.label()) {
        l.active = false;
    }
    tell_all(window.app_handle());
}

/// Forgets everything a window held: it has just (re)loaded, or closed.
pub fn drop_window(app: &AppHandle, label: &str) {
    locks().retain(|_, l| l.owner != label);
    tell_all(app);
}

#[tauri::command]
pub fn app_reset(window: WebviewWindow) -> Vec<String> {
    drop_window(window.app_handle(), window.label());
    taken_from(window.label())
}

/// Passes a project from one window's scripting app to the other's editor:
/// `open` switches to it, otherwise it is only refreshed if already loaded.
#[tauri::command]
pub fn editor_send(window: WebviewWindow, project: String, open: bool) {
    let owner = locks().get("editor").map(|l| l.owner.clone());
    if let Some(owner) = owner.filter(|o| o != window.label()) {
        call(window.app_handle(), &owner, if open { "__openProject" } else { "__refreshFlow" }, project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> Vec<(String, i32, u32, u32)> {
        vec![("mid".into(), 0, 2560, 1440), ("right".into(), 2560, 2560, 1440), ("tall".into(), -1080, 1080, 1920)]
    }

    #[test]
    fn automatic_is_primary_plus_vertical_on_the_left() {
        assert_eq!(pick(&desk(), "mid", "", ""), (Some(0), Some(2)));
    }

    #[test]
    fn settings_override_and_bad_ones_fall_back() {
        assert_eq!(pick(&desk(), "mid", "", "off"), (Some(0), None));
        assert_eq!(pick(&desk(), "mid", "right", "mid"), (Some(1), Some(0)));
        assert_eq!(pick(&desk(), "mid", "unplugged", "unplugged"), (Some(0), Some(2)));
        assert_eq!(pick(&desk()[..2], "mid", "", ""), (Some(0), None));
        assert_eq!(pick(&desk(), "mid", "mid", "mid"), (Some(0), Some(2)));
    }

    #[test]
    fn a_program_is_in_one_window_until_left() {
        let mut l = BTreeMap::new();
        assert_eq!(claim(&mut l, "main", "editor"), Ok(None));
        assert_eq!(claim(&mut l, "side", "editor"), Err(()));
        assert_eq!(claim(&mut l, "side", "script"), Ok(None));
        l.get_mut("editor").unwrap().active = false;
        assert_eq!(claim(&mut l, "side", "editor"), Ok(Some("main".into())));
    }
}
