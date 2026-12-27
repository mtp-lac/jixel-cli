# Windows comparison

Run from the repository root with Python 3.11+ and the Rust build prerequisites.
The example uses the saved first-update candidate. Check its SHA-256 against
its build report before timing. Supply a different path for other builds.

~~~powershell
python -m pip install pillow numpy psutil
cargo build --locked --release --example bench_check
$base = 'target/first-update/candidate/release/jixel-cli.exe'
Get-FileHash $base
python benchmarks/run.py --baseline $base --out target/second-update/before --cases large --threads 4 --seed 42 --repetitions 5
cargo build --locked --release --bins --example verify --target-dir target/second-update/candidate
$new = 'target/second-update/candidate/release/jixel-cli.exe'
python benchmarks/run.py --baseline $base --candidate $new --out target/second-update/bench --cases large --threads 4 --seed 42 --repetitions 5
~~~

Use a fresh output directory every time. Omit `--cases large` for the smoke
set (8 × 8 startup control, JPEG reconstruction, float EXR, gray+alpha 16-bit
and seeded 1080p RGB texture). The full set adds 4000 × 3000 RGBA8 with opaque,
forced and retained alpha, standard lossless, a lossless RGB gain map, 4K lossy
and 8K fast lossless. Allow several GiB of RAM and disk space. Select individual
cases with e.g. `--cases opaque gain`. No downloads or personal images are used.
Use the same Python packages, Cargo resolution and host between runs. Compare
the input, map and executable hashes in `raw.csv` before comparing timings.

Each case gets an initial process smoke check (cold, without clearing OS caches),
one warm-up and five timed runs by default. The binary order alternates between
timed passes. Wall time includes process launch and file I/O. Windows peak
working set is polled about every millisecond, so short runs can be noisy.
The summary gives medians and [minimum, maximum]. Failures, missing outputs
and missing memory samples invalidate the run. No timing threshold is enforced.

The checker uses the CLI input decoder to verify the native layout and
jxl-oxide to decode each distinct output outside the timed interval. It compares
native lossless pixels (RGB after stripping), reconstructs JPEG bytes, and checks
lossy dimensions. Gain-map hashes cover the entire container. Rust regressions
also compare alpha-bearing maps to their expected alpha-free equivalents.
One output per distinct case/hash is kept. Mismatched hashes within a case
fail the comparison after logging the measurements.
