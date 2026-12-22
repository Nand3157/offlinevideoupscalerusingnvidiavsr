param(
    [string]$InnoCompiler = "${env:LOCALAPPDATA}\Programs\Inno Setup 6\ISCC.exe",
    [string]$OutputDirectory = "$PSScriptRoot\..\release-artifacts"
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path -LiteralPath $InnoCompiler)) {
    throw "Install Inno Setup 6 or supply -InnoCompiler with the path to ISCC.exe."
}
& "$PSScriptRoot\build-windows.cmd" build --release --locked
if ($LASTEXITCODE -ne 0) { throw "Rust build failed." }
$output = (New-Item -ItemType Directory -Force -Path $OutputDirectory).FullName
$exe = (Resolve-Path "$PSScriptRoot\target\release\vsr-studio-gpui.exe").Path
& $InnoCompiler "/DAppExe=$exe" "/DOutputPath=$output" "$PSScriptRoot\installer.iss"
if ($LASTEXITCODE -ne 0) { throw "Installer build failed." }
$portable = Join-Path $output "VSR-Studio-GPUI-3.0.0-Portable.zip"
Compress-Archive -LiteralPath $exe, "$PSScriptRoot\README.md", "$PSScriptRoot\..\vendor\7zip\License.txt", "$PSScriptRoot\vendor\gpui\LICENSE-APACHE" -DestinationPath $portable -Force
Write-Output "Created Windows packages in $output"
