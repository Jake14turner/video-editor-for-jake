//! OpenAI Codex as the alternative to Claude Code for the animation pipeline:
//! `codex exec`, headless, with the Blender MCP server handed to it per run so
//! the user's own Codex settings are never touched.
use std::fs;
use std::path::{Path, PathBuf};

/// `codex` on PATH, or the standalone CLI the Codex app keeps in ~/.codex.
pub(crate) fn codex_command() -> Result<std::process::Command, String> {
    if let Ok(c) = crate::tool_command("codex") {
        return Ok(c);
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).ok_or("no home folder")?;
    let base = PathBuf::from(home).join(".codex").join("packages").join("standalone");
    let exe = Path::new("bin").join(if cfg!(windows) { "codex.exe" } else { "codex" });
    let mut releases: Vec<PathBuf> = fs::read_dir(base.join("releases")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    releases.sort_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
    releases.push(base.join("current"));
    let found = releases.into_iter().rev().map(|r| r.join(&exe)).find(|p| p.is_file()).ok_or(
        "Couldn't find Codex. Install the Codex CLI (`npm install -g @openai/codex`), run `codex login`, then restart Lit Studio.",
    )?;
    let mut c = std::process::Command::new(found);
    crate::quiet(&mut c);
    Ok(c)
}

fn is_image(p: &str) -> bool {
    let p = p.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|e| p.ends_with(e))
}

/// The arguments of one run. `blender` is the path to `uvx` when Blender tools
/// are wanted; without it the run is read-only.
fn args(cwd: &Path, reply: &Path, model: Option<&str>, images: &[String], blender: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = ["exec", "--skip-git-repo-check", "--ephemeral", "--ignore-user-config", "--color", "never"].map(String::from).to_vec();
    a.push("-s".into());
    a.push(if blender.is_some() { "workspace-write" } else { "read-only" }.into());
    a.push("-C".into());
    a.push(cwd.to_string_lossy().into_owned());
    a.push("-o".into());
    a.push(reply.to_string_lossy().into_owned());
    if let Some(m) = model.filter(|s| !s.trim().is_empty()) {
        a.push("-m".into());
        a.push(m.into());
    }
    // Windows caps a command line near 32K characters, so stop attaching before
    // then; anything left out can still be opened from its path in the prompt.
    let mut used = 0;
    for i in images.iter().filter(|p| is_image(p)) {
        used += i.len() + 9;
        if used > 24_000 {
            break;
        }
        a.push(format!("--image={}", i));
    }
    // TOML literal (single-quoted) strings: nothing in them needs escaping.
    let mut config = vec!["model_reasoning_effort='high'".to_string()];
    if cfg!(windows) {
        config.push("windows.sandbox='elevated'".into());
    }
    if let Some(uvx) = blender {
        config.push(format!("mcp_servers.blender.command='{}'", uvx));
        config.push("mcp_servers.blender.args=['mcp-for-blender']".into());
        config.push("mcp_servers.blender.default_tools_approval_mode='approve'".into());
        config.push("mcp_servers.blender.startup_timeout_sec=120".into());
        // A render batch can take minutes.
        config.push("mcp_servers.blender.tool_timeout_sec=1500".into());
        if let Ok(port) = std::env::var("BLENDER_PORT") {
            config.push(format!("mcp_servers.blender.env.BLENDER_PORT='{}'", port));
        }
    }
    for c in config {
        a.push("-c".into());
        a.push(c);
    }
    a.push("-".into());
    a
}

/// Runs Codex with the prompt on stdin and returns its final message.
pub fn run(prompt: &str, use_blender: bool, cwd: &Path, timeout: std::time::Duration, model: Option<&str>, images: &[String]) -> Result<String, String> {
    let mut cmd = codex_command()?;
    let uvx = match use_blender {
        true => Some(crate::find_tool("uvx").ok_or("`uvx` isn't installed, and the Blender tools run through it.")?.to_string_lossy().into_owned()),
        false => None,
    };
    let reply = cwd.join(format!("codex_reply_{}.txt", crate::now_ms()));
    let tools = if use_blender {
        "\n\nYou are running in Codex. The Blender tools are the `blender` MCP server's (execute_blender_code, look and so on; written mcp__blender__* above). Wherever these instructions say to use Read on an image, look at it with view_image."
    } else {
        "\n\nYou are running in Codex. Images listed above are attached to this message; wherever these instructions say to use the Read tool on one, look at the attachment, or open it with view_image."
    };
    cmd.args(args(cwd, &reply, model, images, uvx.as_deref())).current_dir(cwd);
    let ran = crate::run_with_timeout(cmd, Some(format!("{}{}", prompt, tools)), timeout, "Codex");
    let said = fs::read_to_string(&reply).unwrap_or_default();
    let _ = fs::remove_file(&reply);
    let ran = ran?;
    if !ran.ok {
        let log = if ran.stderr.trim().is_empty() { &ran.stdout } else { &ran.stderr };
        let tail: Vec<&str> = log.lines().rev().take(12).collect();
        return Err(format!("Codex exited with an error.\n{}", tail.into_iter().rev().collect::<Vec<_>>().join("\n")));
    }
    Ok(if said.trim().is_empty() { ran.stdout } else { said })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_runs_can_write_and_planning_cannot() {
        let (d, r) = (Path::new("w"), Path::new("w/r.txt"));
        let imgs = vec!["a.png".to_string(), "model.blend".to_string()];
        let plan = args(d, r, Some("m"), &imgs, None);
        assert!(plan.contains(&"read-only".to_string()) && !plan.iter().any(|a| a.starts_with("mcp_servers")));
        assert_eq!(plan.iter().filter(|a| a.starts_with("--image=")).count(), 1);
        let gen = args(d, r, None, &[], Some(r"C:\a b\uvx.exe"));
        assert!(gen.contains(&"workspace-write".to_string()) && !gen.contains(&"-m".to_string()));
        assert!(gen.contains(&r"mcp_servers.blender.command='C:\a b\uvx.exe'".to_string()));
        assert_eq!(gen.last().unwrap(), "-");
    }
}
