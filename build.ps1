$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
python -m pip install -r requirements-build.txt
if ($LASTEXITCODE -ne 0) { throw "Dependency installation failed." }
python -m PyInstaller --noconfirm --clean --onefile --windowed --name "VSR Studio" app.py
if ($LASTEXITCODE -ne 0) { throw "Executable build failed." }
Write-Host "Built dist\VSR Studio.exe"
