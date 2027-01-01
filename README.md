# jixel-cli - JPEG XL Encoder CLI

A Windows and Linux command-line adapter for the [jixel](https://github.com/awxkee/jixel)
JPEG XL encoder library. The library is used **unmodified** as a crates.io
dependency, and the command-line interface follows **libjxl's
`cjxl`**: same positionals, flag spellings, and default semantics wherever
jixel's API can express them. See [docs/cjxl-alignment.md](<docs/cjxl-alignment.md>)
for the full diff.

[Download the nightly Windows or Linux build](https://github.com/mtp-lac/jixel-cli/releases/tag/nightly)
for the latest changes on `main`. Nightly builds are GitHub prereleases and
are never published to crates.io.

## Usage

```
jixel-cli [OPTIONS] INPUT [OUTPUT]
```

On Linux, extract the `linux-x86_64.tar.gz` release asset and run `./jixel-cli`
(or install it on your `PATH`). Linux releases target x86-64 GNU/Linux and
are built on Ubuntu 24.04. For other Linux environments, see
[building from source](docs/building.md#linux).

```sh
./jixel-cli photo.png photo.jxl -d 0
./jixel-cli photo.png - --stats > photo.jxl
./jixel-cli - - < photo.jpg > photo.jxl
```

The examples below use the Windows executable name `jixel-cli.exe`; on Linux,
use `jixel-cli` instead.

```powershell
# cjxl-style invocations
jixel-cli.exe photo.png photo.jxl              # visually lossless (d=1.0)
jixel-cli.exe photo.png photo.jxl -d 0         # mathematically lossless
jixel-cli.exe photo.png photo.jxl -q 85        # JPEG-style quality
jixel-cli.exe photo.jxl photo-new.jxl -d 0     # preserve decoded first-frame pixels
jixel-cli.exe photo.jpg out.jxl                # automatic lossless JPEG transcode
jixel-cli.exe photo.jpg out.jxl -j 0           # preserve decoded JPEG pixels
jixel-cli.exe photo.jpg out.jxl -j 0 -d 1.5    # recompress JPEG pixels lossily
jixel-cli.exe big.png out.jxl -e 9 --splines   # maximum density + splines
jixel-cli.exe art.png out.jxl -m 1             # lossy modular arm
jixel-cli.exe photo.png out.jxl --fast-lossless --num_threads 4
jixel-cli.exe photo.png new.jxl --no-clobber
jixel-cli.exe photo.png out.jxl --fast-lossless --exif camera.tif --xmp edits.xmp
jixel-cli.exe icon.png out.jxl --strip_alpha 2 --num_threads 4
jixel-cli.exe hdr.jpg out.jxl -j 0 -d 1 -e 9 --arbiter cvvdp
jixel-cli.exe base.png out.jxl --gain-map gain.png --gain_map_min -1
jixel-cli.exe wide.png out.jxl --coding-transform ycbcr
jixel-cli.exe photo.png out.jxl --progressive_dc 1 --group_order center-first
jixel-cli.exe photo.png out.jxl --progressive_dc 1 --progressive_dc_levels 2
```

Use a regular file for `OUTPUT` or `-` for stdout. Omitting `OUTPUT` changes
the extension to `.jxl`, so `photo.png` becomes
`photo.jxl`. **Choose a different output for JXL input.** The CLI rejects
paths that point to the input file, including hard links. It replaces other
existing outputs after writing and closing a temporary file in the destination
directory. Other hard links keep their old contents. An output symlink is
replaced at the link itself. Windows can block replacement if another program
has the file open without delete sharing. In that case the old output remains.

Use `--no-clobber` to require a new file, including when the name is derived
or the input comes from stdin. It rejects existing entries (even dangling
links) before reading input and checks again at commit so a competing writer
keeps its file. It cannot be used with stdout.

JPEG input defaults to lossless transcoding (`-j 1`), with reconstruction
data enabled. Use `-j 0` to supply `--icc-profile`, `--orientation`,
`--color-space` (even `srgb`), `--exif`, `--xmp` or `--gain-map`. This gives
up original JPEG reconstruction. The decoded pixels are encoded losslessly
unless you specify a positive distance or a quality below 100.

## Pipes (`-` for stdin/stdout)

`-` as `INPUT` reads the image from stdin; `-` as `OUTPUT` writes the JXL
bytes to stdout. All status output goes to stderr, so stdout stays clean
for binary data.

```powershell
# stdin -> file
Get-Content photo.png -AsByteStream -Raw | jixel-cli.exe - out.jxl
# file -> stdout (captured with cmd: PowerShell `>` would re-encode binary output)
cmd /c "jixel-cli.exe photo.png - > out.jxl"
# stdin -> stdout
cmd /c "jixel-cli.exe - - < photo.png > out.jxl"
# JPEG stdin is transcoded losslessly, like a JPEG file input
Get-Content photo.jpg -AsByteStream -Raw | jixel-cli.exe - out.jxl
```

With `-` as `INPUT`, `OUTPUT` is required — bare `jixel-cli -` is an error,
because no output file name can be derived from stdin. This is pipe support
only, not streaming encode/decode: there is no `--streaming_input/output`
(cjxl's streaming flags have no jixel API; see
[docs/cjxl-alignment.md](<docs/cjxl-alignment.md>)).

On Windows, piped stdin/stdout are binary-safe: Rust reads/writes them via
the Win32 `ReadFile`/`WriteFile` APIs, not the C runtime stdio, so there is
no text-mode CRLF translation to disable.

## Reports

```powershell
# Detailed statistics on stderr, JXL bytes on stdout
cmd /c "jixel-cli.exe photo.png - --stats > photo.jxl"
# One JSON object on stdout after the file has been saved
jixel-cli.exe photo.png photo.jxl --json | ConvertFrom-Json
```

`--stats` replaces the usual summary and works with `-v`. `--json` requires
file output and suppresses routine messages. Errors and actionable warnings
go to stderr. Choose only one of `--stats`, `--json` and `--quiet`. JSON also
conflicts with `-v`. Invalid combinations fail before reading stdin.
Failures exit 1 without a success report. If writing the report itself fails,
the completed output remains in place.

An example of the single UTF-8 line in schema version 1 follows.

```json
{"schema_version":1,"input":"photo.png","output":"photo.jxl","mode":"vardct","input_bytes":8192,"output_bytes":2048,"savings_percent":75.0,"width":128,"height":128,"bit_depth":8,"distance":1.0,"effort":7,"thread_limit":4,"elapsed_ms":16.0,"encode_ms":12.0,"bpp":1.0,"mp_per_s":1.024}
```

- `mode` describes the configured path (`vardct`, `modular`, `auto`,
  `lossless`, `fast-lossless` or `jpeg-transcode`). Auto does not identify
  the winning encoder. `thread_limit` is the configured worker limit.
- `input` is `-` for stdin. `input_bytes` counts only the primary image.
  Savings are 100 × (1 − output bytes / input bytes) and can be negative.
  `bpp` includes container overhead. Dimensions and sample depth describe
  the decoded input before display orientation.
- `elapsed_ms` runs from output resolution through file commit or stdout
  flush, including input reads, decoding and preparation. `mp_per_s` uses
  that total. `encode_ms` covers the encoder call, excluding preparation,
  I/O and reporting.
- Unavailable values and ratios with zero denominators are `null`.
  JPEG transcoding skips pixel decoding, so dimensions, depth, distance,
  bpp and throughput are null. Fast lossless has no effort value.

## Options

Use `-h` for grouped options and `--help` for details. Multiword option
names accept either hyphens or underscores, for example `--num-threads`
and `--num_threads`. Supply each option once regardless of spelling, except for repeatable `-v` (`--verbose`).
Option values keep their existing spellings.

### cjxl-compatible flags

| Flag | Meaning |
|------|---------|
| `-d, --distance <0.0..25.0>` | 0 = lossless. Default 1.0 (JPEG/GIF input: 0) |
| `-q, --quality <0..100>` | maps to distance; 100 = lossless; exclusive with `-d` |
| `-e, --effort <1..10>` | default 7; maps onto jixel's six tiers: 1 UltraFast, 2–3 Fastest, 4–7 Fast, 8 Medium, 9 Slow, 10 ExtraSlow |
| `-j, --lossless_jpeg <0\|1>` | JPEG transcode control; default 1 on JPEG input |
| `--allow_jpeg_reconstruction <0\|1>` | keep/omit the JBRD reconstruction box |
| `-m, --modular <0\|1\|2>` | VarDCT / Modular / auto (2 = jixel both-arms) |
| `-p, --progressive` | progressive encoding |
| `--progressive_dc <0\|1>` | lossy VarDCT progressive DC frame; 1 = previews refine from 1:256 to 1:8 before AC (default off, lossy-only) |
| `--group_order <scanline\|center-first\|diagonals>` | group storage order for progressive rendering (default scanline; `diagonals` is jixel-only) |
| `--strip_alpha <-1\|0\|1\|2>` | alpha stripping mode (-1 = encoder chooses) |
| `--faster_decoding <0..4>` | lossless decode-speed vs density |
| `--num_threads <-1\|0\|N>` | -1 machine default, 0 = single-threaded |
| `--patches <0\|1>` | patch dictionary (default: on, auto-off with `-p`) |
| `--dots <0\|1>` | bright/dark spot coding (default: off; takes effect at effort 9-10) |
| `--intensity_target <nits>` | HDR peak luminance hint |
| `--container <0\|1>` | `0`/unset ok; `1` rejected (jixel cannot force containers) |
| `--quiet`, `-v/--verbose`, `-V/--version`, `-h/--help` | as in cjxl |

Output format (`Encoding [VarDCT, d1.000, effort: 7]` /
`Compressed to 380 bytes (0.247 bpp).`) and exit codes (0 ok, 1 error)
mirror cjxl.

### jixel-only extensions

`--lossless` (alias `-d 0`), `--fast-lossless`, `--splines`,
`--learned-rate <0\|1>`, `--arbiter <ssimulacra2\|cvvdp>`,
`--coding-transform <xyb\|ycbcr\|rgb>`,
`--progressive_dc_levels <LEVELS>`,
`--color-space <srgb\|srgb-linear\|display-p3\|bt2020-pq\|bt2020-hlg>`,
`--icc-profile <FILE>`, `--orientation <1-8>`.

`--progressive_dc_levels <LEVELS>` limits how many squeeze levels the
`--progressive_dc 1` frame keeps (finest first; each level halves the preview
resolution). Unset squeezes down to an 8x8 preview; values clamp to what the DC
image allows. It is a jixel-only knob — cjxl's `--progressive_dc` has no level
control — and it requires `--progressive_dc=1`.

`--learned-rate` is the switch for jixel's learned rate pricing (default on;
pass `0` to disable). It has no cjxl counterpart.

`--arbiter` selects the perceptual metric the lossy encoder tunes its
rate-distortion decisions for (new in jixel 0.4.1; default `ssimulacra2`):

| Value | Meaning |
|-------|---------|
| `ssimulacra2` | SSIMULACRA 2 (default) |
| `cvvdp` | ColorVideoVDP via `cvvdp-lite`; prefers different transform and trellis trade-offs, aimed at HDR and color-accuracy-critical content |

`--coding-transform` selects the color transform lossy frames are coded in
(default `xyb`):

| Value | Meaning |
|-------|---------|
| `xyb` | perceptual XYB (default; required for CVVDP) |
| `ycbcr` | JPEG-matrix Cb/Y/Cr, decoder-inverted |
| `rgb` | samples unchanged (R/G/B, or C/M/Y for CMYK) |

Both are **lossy-only**: they are rejected (not silently ignored) at lossless
distance, with `--fast-lossless`, and on the lossless-JPEG-transcode path. Like
`--learned-rate`, `--arbiter` only changes the output at effort 9-10
(jixel `Speed::Slow`), because the faster tiers do not run the decisions that
consult the metric.

`--fast-lossless` encodes 8-bit and 16-bit integer images. It supports
`--strip_alpha`, `--color-space`, `--icc-profile`, `--orientation`,
`--num_threads`, `--exif` and `--xmp`. Small images may use fewer workers
than requested. Distance, quality, effort, lossy tuning and gain maps are
unavailable in this mode.

Both pixel encoders accept `--exif camera.tif` (raw TIFF starting at its
byte-order marker) and `--xmp edits.xmp` (the original XMP packet). Omit
JXL box headers, the EXIF offset and any JPEG APP1 prefix. Either sidecar
requests a JXL container. The CLI embeds the supplied bytes without extracting
or rewriting metadata. For JPEG pixels, add `-j 0`.

Both `--num_threads -1` and `--num_threads=-1` select machine parallelism.
The same two forms work for `--strip_alpha` and `--gain_map_min`.

## Further documentation

| Topic | Document |
|-------|----------|
| Reproducible Windows benchmarks | [benchmarks/README.md](benchmarks/README.md) |
| Effort / speed tiers, per-mode meaning, feature gating | [docs/effort.md](<docs/effort.md>) |
| Default settings (CLI and jixel library) | [docs/default-settings.md](<docs/default-settings.md>) |
| Release notes (jixel 0.4.1–0.5.7) | [docs/release-notes.md](<docs/release-notes.md>) |
| Supported input formats & bit depths | [docs/supported-inputs.md](<docs/supported-inputs.md>) |
| Requirements, building & testing | [docs/building.md](<docs/building.md>) |
| cjxl alignment (exhaustive flag diff) | [docs/cjxl-alignment.md](<docs/cjxl-alignment.md>) |

## License

BSD-3-Clause OR Apache-2.0 (dual-licensed like jixel). jixel is unmodified.
