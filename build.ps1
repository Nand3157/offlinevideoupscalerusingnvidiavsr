$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
python -m pip install -r requirements-build.txt
if ($LASTEXITCODE -ne 0) { throw "Dependency installation failed." }
python -m PyInstaller --noconfirm --clean --onefile --windowed --noupx --name "VSR Studio" --add-binary "vendor\7zip\7z.exe;vendor\7zip" --add-binary "vendor\7zip\7z.dll;vendor\7zip" --add-data "vendor\7zip\License.txt;vendor\7zip" app.py
if ($LASTEXITCODE -ne 0) { throw "Executable build failed." }
Write-Host "Built dist\VSR Studio.exe"
