param(
    [string]$ArtifactsPath = "target/build-artifacts.jsonl"
)

$ErrorActionPreference = "Stop"

# Cargo reports the executable paths, including platform suffixes and hashes.
$testBinaries = @(Get-Content -LiteralPath $ArtifactsPath | ConvertFrom-Json |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable } |
    ForEach-Object { $_.executable } | Sort-Object -Unique)

if ($testBinaries.Count -eq 0) {
    throw "No compiled Rust test executables found in $ArtifactsPath"
}

foreach ($testBinary in $testBinaries) {
    Write-Host "Running $testBinary"
    & $testBinary
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
