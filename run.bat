@echo off
cd /d "%~dp0"
if not exist node_modules (
  echo Installing dependencies - first run only, this can take a minute or two...
  call npm install
  if errorlevel 1 (
    echo npm install failed - check your internet connection and that Node.js is installed, then try again.
    pause
    exit /b 1
  )
)
echo Building and launching Lit Studio...
call npm run tauri dev
pause
