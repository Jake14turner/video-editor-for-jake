<#
 Lit Studio — one-time setup for the Fusion "Generate" button.

 Wires Claude Code (using your Claude subscription, no API key) to Blender
 via the mcp-for-blender MCP server (https://github.com/ahujasid/mcp-for-blender),
 so the Fusion chat can actually build and render animations in Blender.

 Run this once in a normal PowerShell window (not as admin needed).
#>

Write-Host "=== Lit Studio: Blender + Claude Code setup ===" -ForegroundColor Cyan

# 1. uv — required by mcp-for-blender
if (-not (Get-Command uv -ErrorAction SilentlyContinue)) {
    Write-Host "`nInstalling uv..." -ForegroundColor Yellow
    winget install --id=astral-sh.uv -e
    Write-Host "uv installed. If 'uv' isn't found below, close this window and re-run the script in a new terminal." -ForegroundColor Yellow
}

# 1b. ffmpeg — the animation pipeline needs it to read frames, find cuts,
#     transcribe the voiceover (its whisper filter) and encode the renders.
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
    Write-Host "`nInstalling ffmpeg..." -ForegroundColor Yellow
    winget install --id Gyan.FFmpeg -e --accept-source-agreements --accept-package-agreements
}

# 2. Claude Code CLI
if (-not (Get-Command claude -ErrorAction SilentlyContinue)) {
    Write-Host "`nInstalling Claude Code CLI..." -ForegroundColor Yellow
    npm install -g @anthropic-ai/claude-code
}

# 3. Log in with your Claude subscription (Pro/Max/Ultra) — no API key needed.
#    This opens a browser tab; approve it, then the token prints below.
Write-Host "`nA browser tab will open — approve it with your Claude account." -ForegroundColor Yellow
Write-Host "When it prints a token, copy it (you won't be able to see it again)." -ForegroundColor Yellow
claude setup-token
$token = Read-Host "`nPaste the token that was printed above"
if ($token) {
    [System.Environment]::SetEnvironmentVariable("CLAUDE_CODE_OAUTH_TOKEN", $token, "User")
    Write-Host "Saved. New terminals (and Lit Studio after a restart) will pick it up." -ForegroundColor Green
} else {
    Write-Host "No token entered — skipped. Re-run this script, or run 'claude setup-token' yourself and set CLAUDE_CODE_OAUTH_TOKEN manually." -ForegroundColor Red
}

# 4. Wire Claude Code + Blender together; installs & enables the Blender addon.
Write-Host "`nConfiguring Claude Code <-> Blender bridge..." -ForegroundColor Yellow
uvx mcp-for-blender setup --yes

Write-Host "`n=== Done ===" -ForegroundColor Green
Write-Host "Next time you want Fusion to actually generate something:"
Write-Host "  1. Open Blender."
Write-Host "  2. Press N in the 3D viewport, open the 'MCP for Blender' tab, click 'Start MCP Server' (if it isn't already running)."
Write-Host "  3. Restart Lit Studio (so it picks up the saved token) and hit Send in a Fusion chat."
