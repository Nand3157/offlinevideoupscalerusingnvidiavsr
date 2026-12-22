param([Parameter(Mandatory = $true)][string]$Tag)

$ErrorActionPreference = "Stop"
$version = $Tag -replace '^v(?=\d+\.\d+\.\d+$)', ''
$changelog = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot "../CHANGELOG.md")
$sections = [regex]::Split($changelog, '(?m)^## \[([^\]]+)\][^\n]*\n')
for ($i = 1; $i -lt $sections.Length; $i += 2) {
    if ($sections[$i] -eq $version -and $sections[$i + 1].Trim()) {
        Write-Output $sections[$i + 1].Trim()
        exit 0
    }
}
Write-Error "No changelog entry for $Tag"
