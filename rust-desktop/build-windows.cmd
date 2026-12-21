@echo off
setlocal
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where link.exe >nul 2>nul
if errorlevel 1 (
  if not exist "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" (
    echo Visual Studio 2022 C++ Build Tools and Windows SDK are required.
    exit /b 1
  )
  call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
  if errorlevel 1 exit /b 1
)
if /i "%~1"=="test" (
  cargo test --manifest-path src-tauri\Cargo.toml
  if errorlevel 1 exit /b 1
  exit /b 0
)
call npm run tauri build
exit /b %errorlevel%
