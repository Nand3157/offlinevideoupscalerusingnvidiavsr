$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$compiler = Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $compiler) {
    $candidates = @(
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    $compiler = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $compiler) { throw "Install Inno Setup 6 before building the installer." }
if (-not (Test-Path -LiteralPath "dist\VSR Studio.exe")) {
    throw "Build the executable with build.ps1 first."
}
& $compiler "installer.iss"
if ($LASTEXITCODE -ne 0) { throw "Installer build failed." }
Write-Host "Built VSR-Studio-Setup-1.0.4.exe"
