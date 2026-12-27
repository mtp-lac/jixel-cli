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

The release workflow polls upstream stable releases every three hours, syncs
both versions, and publishes `vX.Y.Z` with a
`jixel-cli-jxl-X.Y.Z-windows-x86_64.zip` asset. It also builds the current `main`
once a day as the rolling `nightly` prerelease, with a
`jixel-cli-jxl-X.Y.Z-nightly-windows-x86_64.zip` asset. Nightly refers to the
CLI snapshot; it uses the same pinned crates.io library as the stable build.
Its release notes record the source commit, and its binary reports `X.Y.Z`.
Both channels can be selected manually using the workflow's `channel` input.
Each release verifies the manifest, resolved library, and binary versions.

Stable releases also publish `jixel-cli` to crates.io from the corresponding
`vX.Y.Z` tag. Nightly releases never publish crates. The repository must have a
`CARGO_REGISTRY_TOKEN` Actions secret containing a crates.io API token with
publish access to `jixel-cli`.

Every stable poll checks crates.io, including when the GitHub release already
exists. Already published versions are skipped; missing versions are recovered
from the release tag after verifying a published stable GitHub release exists.
Failed builds and failed releases do not publish crates. After fixing a missing
or expired token, rerun the failed publishing job or wait for the next stable
poll.

The prepare job checks publishing conditions and shell error handling before
releasing. Run these regression checks locally with PyYAML installed:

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
metadata validation and multigroup fast-lossless round trips.

Build the CLI and verifier together so both decode JPEG pixels with the
same dependencies. The matrix clears `test-output/*.jxl` in its working
copy. The checked-in fixtures are sufficient for these tests.

```powershell
cargo build --release --bins --example verify
.\run-tests.ps1                              # 107-case cjxl-syntax matrix
.\target\release\examples\verify.exe         # 59 decode checks (jxl-oxide)
```

`verify` decodes every output with **jxl-oxide** (independent pure-Rust
decoder, also the JXL input decoder): 22 lossless streams must round-trip
**bit-exact** (including 32-bit float RGB and RGBA, every effort tier, and
JXL input), lossy streams must decode with sane PSNR. The Windows run passed
**30/30 Rust tests, 107/107 CLI cases and 59/59 verification cases**.
