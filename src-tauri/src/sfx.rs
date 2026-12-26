//! The sound board browses a folder of the user's choosing. Hit points and
//! number keys are remembered in Videos/Lit Studio/board.json.

use crate::projects::{base, clean, header};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const TYPES: [&str; 7] = ["wav", "mp3", "ogg", "m4a", "aac", "flac", "opus"];

pub(crate) fn is_sound(file: &str) -> bool {
    Path::new(file)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| TYPES.contains(&e.to_ascii_lowercase().as_str()))
}

/// The board only ever reads or removes sound files.
fn sound(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if p.is_absolute() && is_sound(path) && p.is_file() {
        Ok(p)
    } else {
        Err(format!("Couldn't find the sound {}.", path))
    }
}

/// A name in `dir` that doesn't overwrite anything: "pop.wav", "pop 2.wav", ...
fn unused(dir: &Path, file: &str) -> String {
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let mut name = file.to_string();
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{} {}.{}", stem, n, ext);
        n += 1;
    }
    name
}

#[derive(Serialize)]
pub struct Listing {
    folders: Vec<String>,
    files: Vec<String>,
}

fn list(dir: &Path) -> Result<Listing, String> {
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    for e in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if e.path().is_dir() {
            folders.push(name);
        } else if is_sound(&name) {
            files.push(name);
        }
    }
    folders.sort_by_key(|n| n.to_lowercase());
    files.sort_by_key(|n| n.to_lowercase());
    Ok(Listing { folders, files })
}

#[tauri::command]
pub fn sfx_pick_folder() -> Option<String> {
    rfd::FileDialog::new().pick_folder().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn sfx_list_dir(path: String) -> Result<Listing, String> {
    crate::off_main(move || list(Path::new(&path))).await
}

/// A file dropped on the board is copied into the folder being shown.
#[tauri::command]
pub fn sfx_add(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let dir = PathBuf::from(header(&request, "x-dir")?);
    let file = clean(&header(&request, "x-file")?);
    if !dir.is_dir() || !is_sound(&file) {
        return Err(format!("Couldn't add {}.", file));
    }
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(b) => b.as_slice(),
        _ => return Err("Expected raw bytes.".into()),
    };
    fs::write(dir.join(unused(&dir, &file)), bytes).map_err(|e| format!("Couldn't add {}: {}", file, e))
}

#[tauri::command]
pub fn sfx_mkdir(dir: String, name: String) -> Result<(), String> {
    let name = clean(&name);
    if name.is_empty() {
        return Err("That isn't a usable folder name.".into());
    }
    fs::create_dir(Path::new(&dir).join(&name)).map_err(|e| format!("Couldn't create {}: {}", name, e))
}

#[tauri::command]
pub async fn sfx_read(path: String) -> Result<tauri::ipc::Response, String> {
    let p = sound(&path)?;
    let bytes = crate::off_main(move || fs::read(&p).map_err(|e| format!("Couldn't read {}: {}", p.display(), e))).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub fn sfx_meta(app: tauri::AppHandle) -> String {
    base(&app).ok().and_then(|d| fs::read_to_string(d.join("board.json")).ok()).unwrap_or_default()
}

#[tauri::command]
pub fn sfx_save_meta(app: tauri::AppHandle, data: String) -> Result<(), String> {
    let dir = base(&app)?;
    let part = dir.join("board.json.part");
    fs::create_dir_all(&dir)
        .and_then(|_| fs::write(&part, data))
        .and_then(|_| fs::rename(&part, dir.join("board.json")))
        .map_err(|e| format!("Couldn't save the sound board: {}", e))
}

/// Removing a sound moves it to Videos/Lit Studio/Deleted.
#[tauri::command]
pub fn sfx_delete(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let from = sound(&path)?;
    let bin = base(&app)?.join("Deleted");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let file = from.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let to = bin.join(unused(&bin, &file));
    /* a rename can't cross drives, so fall back to copying */
    fs::rename(&from, &to)
        .or_else(|_| fs::copy(&from, &to).and_then(|_| fs::remove_file(&from)))
        .map_err(|e| format!("Couldn't delete {}: {}", file, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_list_only_their_sounds() {
        let dir = std::env::temp_dir().join(format!("litstudio-sfx-list-{}", std::process::id()));
        fs::create_dir_all(dir.join("Clicks")).unwrap();
        fs::write(dir.join("b.WAV"), b"a").unwrap();
        fs::write(dir.join("a.mp3"), b"a").unwrap();
        fs::write(dir.join("notes.txt"), b"a").unwrap();
        let l = list(&dir).unwrap();
        assert_eq!((l.folders, l.files), (vec!["Clicks".to_string()], vec!["a.mp3".to_string(), "b.WAV".to_string()]));
        assert!(sound(dir.join("notes.txt").to_str().unwrap()).is_err());
        assert!(sound(dir.join("a.mp3").to_str().unwrap()).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn adding_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("litstudio-sfx-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("pop.wav"), b"a").unwrap();
        assert_eq!(unused(&dir, "pop.wav"), "pop 2.wav");
        let _ = fs::remove_dir_all(&dir);
    }
}
