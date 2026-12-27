# Requirements

- **Rust 1.94+**, `x86_64-pc-windows-msvc` toolchain
- **Visual Studio Build Tools** (C++ workload) for the MSVC linker
- Network on first build (crates.io)

## Versioning & releases

The CLI package version matches the jixel library version. The dependency is
pinned exactly so Cargo cannot silently build a newer library under an older
CLI version. Both `--version` and the encoding banner use this package version.

To update both versions together (Python 3.11+):

```powershell
python .github/scripts/version.py --sync 0.5.9
python .github/scripts/version.py                # checks alignment
```

Stable releases run only when you manually select `stable` in the Release workflow.
The workflow checks the latest upstream stable release, syncs
both versions, and publishes `vX.Y.Z` with a
`jixel-cli-jxl-X.Y.Z-windows-x86_64.zip` asset. It also builds the current `main`
daily at 00:30 UTC as the rolling `nightly` prerelease, with a
`jixel-cli-jxl-X.Y.Z-nightly-windows-x86_64.zip` asset. Nightly refers to the
CLI snapshot; it uses the same pinned crates.io library as the stable build.
Its release notes record the source commit, and its binary reports `X.Y.Z`.
Both channels can be selected manually using the workflow's `channel` input.
Each release verifies the manifest, resolved library, and binary versions.

Stable releases also publish `jixel-cli` to crates.io from the corresponding
`vX.Y.Z` tag. Nightly releases never publish crates. The repository must have a
`CARGO_REGISTRY_TOKEN` Actions secret containing a crates.io API token with
publish access to `jixel-cli`.

Each manual stable release checks crates.io, including when the GitHub release already
exists. Already published versions are skipped; missing versions are recovered
from the release tag after verifying a published stable GitHub release exists.
Failed builds and failed releases do not publish crates. After fixing a missing
or expired token, rerun the failed publishing job or start another
manual stable run.

The prepare job checks publishing conditions and shell error handling before
releasing. Run these regression checks locally with PyYAML installed and Bash on PATH.
On Windows, put Git Bash before the WSL launcher in PATH for this session.

```powershell
python -m pip install PyYAML==6.0.3
python .github/scripts/test_release.py
```

## Building & testing

```powershell
cd jixel-cli
cargo build --release        # -> target\release\jixel-cli.exe
# or full pipeline:
.\build.ps1 -Test
```

Run `cargo test` for the Rust regressions. On Windows this covers file
identity and replacement failures, signed arguments, JPEG reconstruction,
no-clobber races, report streams, sidecar contents and multigroup
fast-lossless round trips. The ownership tests check that removing alpha
reuses the decoded allocation at the original sample depth.

Build the CLI and verifier together so both decode JPEG pixels with the
same dependencies. The matrix clears `test-output/*.jxl` in its working
copy. The checked-in fixtures are sufficient for these tests.

```powershell
cargo build --release --bins --example verify
.\run-tests.ps1                              # 114-case cjxl-syntax matrix
.\target\release\examples\verify.exe         # 59 decode checks (jxl-oxide)
```

`verify` decodes 59 selected outputs with **jxl-oxide** (independent pure-Rust
decoder, also the JXL input decoder): 22 lossless streams must round-trip
**bit-exact** (including 32-bit float RGB and RGBA, every effort tier, and
JXL input), lossy streams must decode with sane PSNR.
The matrix also exercises file protection,
JSON, statistics on binary pipes, alternate spellings and fast-lossless XMP.

### Comparing builds on Windows

Use [the benchmark runner](../benchmarks/README.md) for the optional synthetic
smoke and large-image cases. Record both executable hashes and keep the same
Cargo resolution for the CLI and verifier. The ignored lockfile must exist
before using `--locked`. On a fresh checkout, `cargo test` creates it.

The following PowerShell commands keep the release matrix isolated from
existing outputs. Run from the repository root.

```powershell
cargo build --locked --release --bins --example verify --target-dir target/second-update/candidate
if ($LASTEXITCODE) { throw 'Build failed' }
$release = Resolve-Path target/second-update/candidate/release
$scratch = New-Item -ItemType Directory (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
Copy-Item -Recurse test-images,run-tests.ps1 -Destination $scratch
New-Item -ItemType Directory "$scratch/target/release" | Out-Null
Copy-Item "$release/jixel-cli.exe" "$scratch/target/release/"
Push-Location $scratch
try {
    pwsh -NoProfile -File ./run-tests.ps1
    if ($LASTEXITCODE) { throw 'Matrix failed' }
    & "$release/examples/verify.exe"
    if ($LASTEXITCODE) { throw 'Verification failed' }
} finally { Pop-Location }
```
