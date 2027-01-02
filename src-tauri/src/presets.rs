//! Video types and their animation presets.
//!
//! A video type is a folder of projects. Its presets live in
//! Videos/Lit Studio/Types/<type>/presets/<id>/ and every project of that type
//! sees the same ones. A project's type is in <project>/type.json; one made
//! from a series belongs to the type named after the series until it is moved.

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::projects::{base, clean, project_dir};

/// The picture slots of a preset.
const SLOTS: [&str; 4] = ["look", "story", "in", "out"];

fn types_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(base(app)?.join("Types"))
}

/// A type name as a folder name, refused rather than silently changed.
fn type_dir(root: &Path, kind: &str) -> Result<PathBuf, String> {
    if kind.is_empty() || clean(kind) != kind {
        return Err(format!("\"{}\" isn't a usable video type name.", kind));
    }
    Ok(root.join(kind))
}

/// Makes a video type, or finds the one already spelled that way (Windows ignores case).
fn make_type(root: &Path, name: &str) -> Result<String, String> {
    let wanted = clean(name);
    if wanted.is_empty() {
        return Err("Give the video type a name.".into());
    }
    if let Some(found) = dir_names(root).into_iter().find(|n| n.to_lowercase() == wanted.to_lowercase()) {
        return Ok(found);
    }
    fs::create_dir_all(root.join(&wanted)).map_err(|e| format!("Couldn't create the video type: {}", e))?;
    Ok(wanted)
}

fn dir_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default()
}

fn json_field(file: &Path, key: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
    v.get(key)?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

/// The type of the project in this folder.
pub(crate) fn kind_of(project: &Path) -> Option<String> {
    json_field(&project.join("type.json"), "type").or_else(|| json_field(&project.join("link.json"), "series"))
}

#[tauri::command]
pub fn type_list(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    let mut all = dir_names(&types_root(&app)?);
    // Series folders, and the types projects already name, count too.
    let home = base(&app)?;
    all.extend(dir_names(&home.join("Series")));
    all.extend(dir_names(&home.join("Projects")).iter().filter_map(|p| kind_of(&home.join("Projects").join(p))));
    all.sort_by_key(|s| s.to_lowercase());
    all.dedup_by_key(|s| s.to_lowercase());
    Ok(all)
}

#[tauri::command]
pub fn project_type(app: tauri::AppHandle, name: String) -> Result<Option<String>, String> {
    Ok(kind_of(&project_dir(&app, &name)?))
}

/// Moves a project into a video type, creating the type if it is new.
#[tauri::command]
pub fn project_set_type(app: tauri::AppHandle, name: String, kind: String) -> Result<String, String> {
    let dir = project_dir(&app, &name)?;
    if !dir.is_dir() {
        return Err("That project no longer exists.".into());
    }
    let kind = make_type(&types_root(&app)?, &kind)?;
    fs::write(dir.join("type.json"), serde_json::json!({ "type": kind }).to_string())
        .map_err(|e| format!("Couldn't move the project: {}", e))?;
    Ok(kind)
}

/* ---------- presets ---------- */

#[derive(Serialize, Deserialize, Clone)]
struct Picture {
    slot: String,
    file: String,
    name: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Meta {
    name: String,
    #[serde(default)]
    md: String,
    #[serde(default)]
    md_name: String,
    #[serde(default)]
    pictures: Vec<Picture>,
}

#[derive(Serialize)]
pub struct PresetInfo {
    id: String,
    name: String,
}

#[derive(Serialize)]
pub struct Shown {
    slot: String,
    file: String,
    name: String,
    url: String,
}

#[derive(Serialize)]
pub struct Preset {
    id: String,
    name: String,
    md: String,
    md_name: String,
    pictures: Vec<Shown>,
    /// A .blend of an approved version, which later ones start from.
    template: bool,
}

fn preset_dir(root: &Path, kind: &str, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Not a preset.".into());
    }
    Ok(type_dir(root, kind)?.join("presets").join(id))
}

fn read_meta(dir: &Path) -> Result<Meta, String> {
    let text = fs::read_to_string(dir.join("preset.json")).map_err(|_| "That preset no longer exists.".to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("That preset can't be read: {}", e))
}

fn write_meta(dir: &Path, meta: &Meta) -> Result<(), String> {
    let part = dir.join("preset.json.part");
    fs::write(&part, serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?)
        .and_then(|_| fs::rename(&part, dir.join("preset.json")))
        .map_err(|e| format!("Couldn't save the preset: {}", e))
}

fn create(root: &Path, kind: &str, name: &str) -> Result<String, String> {
    let presets = type_dir(root, kind)?.join("presets");
    fs::create_dir_all(&presets).map_err(|e| e.to_string())?;
    let mut n = crate::now_ms();
    while presets.join(format!("p{}", n)).exists() {
        n += 1;
    }
    let id = format!("p{}", n);
    fs::create_dir(presets.join(&id)).map_err(|e| e.to_string())?;
    write_meta(&presets.join(&id), &Meta { name: name.to_string(), ..Meta::default() })?;
    Ok(id)
}

fn list(root: &Path, kind: &str) -> Result<Vec<PresetInfo>, String> {
    let presets = type_dir(root, kind)?.join("presets");
    let mut out: Vec<PresetInfo> = dir_names(&presets)
        .into_iter()
        .filter_map(|id| read_meta(&presets.join(&id)).ok().map(|m| PresetInfo { id, name: m.name }))
        .collect();
    // Ids carry their creation time, so this is the order they were made in.
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn mime(file: &str) -> Option<&'static str> {
    match file.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

/// Adds a picture to a slot. The look and storyboard slots hold one; the others up to four.
fn add_picture(dir: &Path, slot: &str, name: &str, data: &str) -> Result<(), String> {
    if !SLOTS.contains(&slot) {
        return Err("Unknown picture slot.".into());
    }
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if mime(name).is_none() {
        return Err("Pictures must be PNG, JPG, WEBP or GIF.".into());
    }
    let data = data.split_once(",").map(|(_, d)| d).unwrap_or(data);
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| "That picture couldn't be read.".to_string())?;
    let mut meta = read_meta(dir)?;
    if slot == "look" || slot == "story" {
        for p in meta.pictures.iter().filter(|p| p.slot == slot) {
            let _ = fs::remove_file(dir.join(&p.file));
        }
        meta.pictures.retain(|p| p.slot != slot);
    } else if meta.pictures.iter().filter(|p| p.slot == slot).count() >= 4 {
        return Err("That slot already holds four pictures.".into());
    }
    let mut n = crate::now_ms();
    while dir.join(format!("{}-{}.{}", slot, n, ext)).exists() {
        n += 1;
    }
    let file = format!("{}-{}.{}", slot, n, ext);
    fs::write(dir.join(&file), bytes).map_err(|e| format!("Couldn't save the picture: {}", e))?;
    meta.pictures.push(Picture { slot: slot.to_string(), file, name: name.to_string() });
    write_meta(dir, &meta)
}

fn load(dir: &Path, id: &str) -> Result<Preset, String> {
    let meta = read_meta(dir)?;
    let pictures = meta
        .pictures
        .iter()
        .filter_map(|p| {
            let bytes = fs::read(dir.join(&p.file)).ok()?;
            let url = format!("data:{};base64,{}", mime(&p.file)?, base64::engine::general_purpose::STANDARD.encode(bytes));
            Some(Shown { slot: p.slot.clone(), file: p.file.clone(), name: p.name.clone(), url })
        })
        .collect();
    Ok(Preset { id: id.to_string(), name: meta.name, md: meta.md, md_name: meta.md_name, pictures, template: dir.join("template.blend").is_file() })
}

#[tauri::command]
pub fn preset_list(app: tauri::AppHandle, kind: String) -> Result<Vec<PresetInfo>, String> {
    list(&types_root(&app)?, &kind)
}

#[tauri::command]
pub fn preset_create(app: tauri::AppHandle, kind: String, name: String) -> Result<String, String> {
    create(&types_root(&app)?, &kind, name.trim())
}

#[tauri::command]
pub async fn preset_load(app: tauri::AppHandle, kind: String, id: String) -> Result<Preset, String> {
    let dir = preset_dir(&types_root(&app)?, &kind, &id)?;
    crate::off_main(move || load(&dir, &id)).await
}

#[tauri::command]
pub fn preset_save(app: tauri::AppHandle, kind: String, id: String, name: String, md: String, md_name: String) -> Result<(), String> {
    let dir = preset_dir(&types_root(&app)?, &kind, &id)?;
    let mut meta = read_meta(&dir)?;
    meta.name = name.trim().to_string();
    meta.md = md;
    meta.md_name = md_name;
    write_meta(&dir, &meta)
}

#[tauri::command]
pub async fn preset_picture_add(app: tauri::AppHandle, kind: String, id: String, slot: String, name: String, data: String) -> Result<(), String> {
    let dir = preset_dir(&types_root(&app)?, &kind, &id)?;
    crate::off_main(move || add_picture(&dir, &slot, &name, &data)).await
}

#[tauri::command]
pub fn preset_picture_remove(app: tauri::AppHandle, kind: String, id: String, file: String) -> Result<(), String> {
    let dir = preset_dir(&types_root(&app)?, &kind, &id)?;
    let mut meta = read_meta(&dir)?;
    if let Some(p) = meta.pictures.iter().find(|p| p.file == file) {
        let _ = fs::remove_file(dir.join(&p.file));
    }
    meta.pictures.retain(|p| p.file != file);
    write_meta(&dir, &meta)
}

/// Deleted presets are kept beside deleted projects.
#[tauri::command]
pub fn preset_delete(app: tauri::AppHandle, kind: String, id: String) -> Result<(), String> {
    let dir = preset_dir(&types_root(&app)?, &kind, &id)?;
    let bin = base(&app)?.join("Deleted");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    fs::rename(&dir, bin.join(format!("preset {} {}", id, crate::now_ms()))).map_err(|e| format!("Couldn't delete the preset: {}", e))
}

/// Keeps a finished version's .blend as what later uses of the preset start from, or forgets it
/// when `stem` is empty.
#[tauri::command]
pub fn preset_template(app: tauri::AppHandle, kind: String, id: String, stem: String) -> Result<(), String> {
    let dir = preset_dir(&types_root(&app)?, &kind, &id)?;
    read_meta(&dir)?;
    let template = dir.join("template.blend");
    if stem.is_empty() {
        return fs::remove_file(template).map_err(|e| e.to_string());
    }
    if !stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Not a render.".into());
    }
    let from = crate::renders_root(&app).join(format!("{}.blend", stem));
    fs::copy(&from, template).map(|_| ()).map_err(|_| "That version's Blender file is gone.".to_string())
}

/* ---------- generating from a preset ---------- */

/// A preset as the Blender run needs it.
pub(crate) struct Recipe {
    name: String,
    md: String,
    /// (what it shows, absolute path)
    pictures: Vec<(&'static str, String)>,
    template: Option<String>,
}

fn fwd(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn recipe_from(dir: &Path) -> Result<Recipe, String> {
    let meta = read_meta(dir)?;
    let mut pictures = Vec::new();
    for (slot, what) in [
        ("story", "STORYBOARD of the whole animation, six panels in one picture"),
        ("look", "what the finished element should look like"),
        ("in", "how it should pop up (entrance)"),
        ("out", "how it should disappear (exit)"),
    ] {
        for p in meta.pictures.iter().filter(|p| p.slot == slot) {
            pictures.push((what, fwd(&dir.join(&p.file))));
        }
    }
    if meta.md.trim().is_empty() && pictures.is_empty() {
        return Err(format!("The preset \"{}\" is empty. Give it a picture or an MD first.", meta.name));
    }
    let template = dir.join("template.blend");
    Ok(Recipe { name: meta.name, md: meta.md, pictures, template: template.is_file().then(|| fwd(&template)) })
}

pub(crate) fn recipe(app: &tauri::AppHandle, kind: &str, id: &str) -> Result<Recipe, String> {
    recipe_from(&preset_dir(&types_root(app)?, kind, id)?)
}

impl Recipe {
    pub(crate) fn images(&self) -> Vec<String> {
        self.pictures.iter().map(|p| p.1.clone()).collect()
    }

    /// The part of the prompt that replaces the game-specific brief: a preset
    /// says what it looks like itself.
    pub(crate) fn brief(&self, stem: &str, nframes: u32, fps: u32, size: (u32, u32), frames_dir: &Path, blend: &Path) -> String {
        let mut p = format!(
            "You have Blender MCP tools (mcp__blender__*) connected to a running Blender on this machine; use \
             execute_blender_code to work in it. Build exactly one short animation clip: an overlay laid over gameplay video, \
             made from the reusable preset \"{name}\".\n\n\
             Ground rules:\n\
             - Do NOT discard or modify whatever is already open. Create a NEW scene named \"{stem}\" (bpy.data.scenes.new), \
               make it the window's active scene and build everything in it.\n\
             - Render settings for that scene: {nframes} frames at {fps} fps (frame_start=1, frame_end={nframes}), resolution \
               {w}x{h}, render.film_transparent = True, image_settings.file_format='PNG', image_settings.color_mode='RGBA', use EEVEE. \
               Make colors come out as designed (view transform 'Standard').\n\
             - Render a PNG image sequence with render.filepath = \"{out}/frame_\" (files frame_0001.png ...). Render in batches if \
               one call might time out. Do not encode a video; Lit Studio does.\n\
             - Save the .blend afterwards to \"{blend}\" (bpy.ops.wm.save_as_mainfile with copy=True).\n\
             - Use only text, shapes and the files given to you. Never invent logos, game art, names or numbers. If what you were \
               asked to show is missing a value or an image, leave it out and say so.\n\
             - Spell every name and number exactly as given.\n\
             - This preset, its pictures, and what the creator typed or attached for this animation are your ONLY design instructions. Do not \
               open, list or borrow from any other file, folder, .blend, scene or object, whether or not it is already open in \
               Blender; they are other animations. The one exception is a template or previous version of THIS animation named below. If the preset names a picture that isn't listed here, do without it and say so.\n\
             - Check rendered frames from the entrance, the hold and the exit with the look tool before you finish.\n",
            name = self.name,
            w = size.0,
            h = size.1,
            out = fwd(frames_dir),
            blend = fwd(blend),
        );
        if let Some(t) = &self.template {
            p.push_str(&format!(
                "\nAPPROVED TEMPLATE: \"{t}\" is an earlier version of this preset the creator approved. Append its scene with \
                 bpy.data.libraries.load (never open_mainfile) and copy it as \"{stem}\". Keep its design, colors, fonts, position \
                 and motion; change only the content and the timing to fit this use.\n"
            ));
        }
        if !self.pictures.is_empty() {
            p.push_str("\nReference pictures from the creator. Open every one with Read before building, and match them closely. Where they show example text or values, those are placeholders: use what was asked for this time.\n");
            for (what, path) in &self.pictures {
                p.push_str(&format!("- {}: {}\n", what, path));
            }
            if self.pictures.iter().any(|x| x.0.starts_with("STORYBOARD")) {
                p.push_str(
                    "The storyboard's panels are stages in time, not things that are all on screen at once. If it has its own labels \
                     or the preset's instructions explain its layout, follow those (rows may be alternative variants). Otherwise it is \
                     six panels read left to right, top row first: (1) the very beginning of the pop-up, (2) halfway through the pop-up, \
                     (3) partway into the animation, (4) the main look, (5) still on screen, mid animation, (6) closing.\n",
                );
            }
        }
        if !self.md.trim().is_empty() {
            p.push_str("\nThe preset's behavior instructions. Follow them:\n");
            p.push_str(self.md.trim());
            p.push('\n');
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lit-presets-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_preset_is_saved_listed_and_put_into_the_prompt() {
        let root = temp("save");
        assert_eq!(make_type(&root, "Rivals Shorts").unwrap(), "Rivals Shorts");
        assert_eq!(make_type(&root, "rivals shorts").unwrap(), "Rivals Shorts");
        let id = create(&root, "Rivals Shorts", "Info card").unwrap();
        let dir = preset_dir(&root, "Rivals Shorts", &id).unwrap();
        add_picture(&dir, "story", "board.png", "data:image/png;base64,aGVsbG8=").unwrap();
        add_picture(&dir, "story", "board2.png", "aGVsbG8=").unwrap();
        for i in 0..4 {
            add_picture(&dir, "in", &format!("{}.jpg", i), "aGVsbG8=").unwrap();
        }
        assert!(add_picture(&dir, "in", "5.jpg", "aGVsbG8=").is_err());
        assert!(add_picture(&dir, "out", "notes.txt", "aGVsbG8=").is_err());
        let shown = load(&dir, &id).unwrap();
        assert_eq!(shown.pictures.iter().filter(|p| p.slot == "story").count(), 1);
        assert_eq!(list(&root, "Rivals Shorts").unwrap()[0].name, "Info card");
        let r = recipe_from(&dir).unwrap();
        let p = r.brief("s", 60, 60, (1920, 1080), &dir, &dir.join("s.blend"));
        assert!(p.contains("STORYBOARD") && p.contains("(6) closing") && p.contains("ONLY design instructions") && !p.contains("Minecraft"));
        assert_eq!(r.images().len(), 5);
        let _ = fs::remove_dir_all(&root);
    }

    /// Renders one preset in the running Blender. LIT_PRESET_DIR is a preset
    /// folder, LIT_AUTO_WORK where the render goes.
    #[test]
    #[ignore]
    fn live_preset() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
        let work = PathBuf::from(env("LIT_AUTO_WORK"));
        let job = crate::ManualJob {
            guide_md: String::new(),
            name: "preset test".into(),
            prompt: "Opponent stats. Title: OPPONENT. Three rows: K/D 2.4, Wins 180, Favorite weapon Shotgun.".into(),
            secs: 3.0,
            width: 1920,
            height: 1080,
            assets: Vec::new(),
            feedback: Vec::new(),
            previous: None,
            agent: None,
            model: Some("sonnet".into()),
            preset: Some(recipe_from(Path::new(&env("LIT_PRESET_DIR"))).unwrap()),
        };
        let r = crate::manual_blocking(work, job).unwrap();
        println!("ok {} stem {:?}\n{}", r.ok, r.stem, r.message);
        assert!(r.ok);
    }

    #[test]
    fn a_preset_run_is_sent_nothing_from_the_channel_guide() {
        let root = temp("only");
        let id = create(&root, "A", "Sweep").unwrap();
        let dir = preset_dir(&root, "A", &id).unwrap();
        add_picture(&dir, "story", "board.png", "aGVsbG8=").unwrap();
        let job = crate::ManualJob {
            guide_md: "CHANNEL-GUIDE".into(),
            name: "a".into(),
            prompt: String::new(),
            secs: 1.0,
            width: 1920,
            height: 1080,
            assets: Vec::new(),
            feedback: Vec::new(),
            previous: None,
            agent: None,
            model: None,
            preset: Some(recipe_from(&dir).unwrap()),
        };
        let p = crate::manual_prompt(&job, "s", 60, 60, &root);
        assert!(!p.contains("CHANNEL-GUIDE") && !p.contains("follow the guidance"));
        assert!(p.contains("follow the preset's instructions"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_presets_and_bad_names_are_refused() {
        let root = temp("bad");
        assert!(type_dir(&root, "../x").is_err());
        assert!(preset_dir(&root, "A", "../x").is_err());
        let id = create(&root, "A", "New").unwrap();
        assert!(recipe_from(&preset_dir(&root, "A", &id).unwrap()).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
