# cjxl interface alignment

Review of `jixel-cli` against **libjxl's `cjxl`** (main branch,
`tools/cjxl_main.cc`), 2026-10. Goal: same invocation syntax and flag
semantics for everything the jixel 0.6.1 public API can express. jixel-only
extensions are listed separately; flags jixel cannot implement are *not*
silently accepted.

```text
cjxl       [OPTIONS] INPUT OUTPUT
jixel-cli  [OPTIONS] INPUT [OUTPUT]
```

## Positional arguments

| cjxl | jixel-cli | Notes |
|------|-----------|-------|
| `INPUT` (required) | `INPUT` (required) | ✓ |
| `OUTPUT` (required) | `OUTPUT` (optional) | Omission replaces the input extension with `.jxl`. Use a distinct name for JXL input. |
| `INPUT` (file) | `INPUT` = `-` | jixel-cli extension: reads the image bytes from stdin (issue #2) |
| `OUTPUT` (file) | `OUTPUT` = `-` | jixel-cli extension: writes the JXL bytes to stdout (issue #2); all status output goes to stderr, so stdout stays binary-clean |

Use regular files for output paths and `-` for stdout. The CLI rejects
aliases of the source, including hard links and Windows
case variants on case-insensitive volumes. The CLI writes a temporary file
in the destination directory and closes it before replacing the output.
Other hard links retain the old contents. An output symlink to an unrelated
file is replaced at the link itself. Permissions and attributes may change.
Windows can reject replacement when a handle denies delete sharing. The old
output survives a failed rename. With `--no-clobber`, the CLI refuses any
existing destination (including dangling links) before reading input and
uses a non-overwriting commit to protect files created during encoding.
This extension requires a file destination.

### stdin/stdout pipes (`-`, issue #2)

`-` is the pipe convention: `jixel-cli - out.jxl` (stdin → file),
`jixel-cli photo.png -` (file → stdout), `jixel-cli - -` (stdin → stdout).
The whole input is still read into memory and encoded as one image — this is
pipe support, **not** streaming encode/decode: cjxl's
`--streaming_input/output` remains deliberately absent (no jixel API) and is
a different, larger job.

Bare `jixel-cli -` with no `OUTPUT` is an error asking for an explicit
output: no file name can be derived from stdin, and silently defaulting to
stdout would discard the "no output" safety net for a typo'd invocation.
File-path flags (`--exif`, `--xmp`, `--icc-profile`, `--gain-map`) stay
file-based; only the positional `INPUT`/`OUTPUT` accept `-`.

Windows binary mode: Rust's `std::io::Stdin`/`Stdout` read and write via the
Win32 `ReadFile`/`WriteFile` APIs, not the C runtime stdio, so there is no
CRT text-mode CRLF translation to disable — piped stdin/stdout are already
binary. The Windows matrix covers file and pipe conversions, JPEG via stdin,
bare `-` and empty stdin. The Rust integration test closes the stdout reader
before supplying stdin, so a broken pipe reliably exercises the write error
and exit code 1.
When capturing stdout in PowerShell, use `cmd /c "... > out.jxl"` — PowerShell
redirection behavior varies by version; the `cmd /c` form handles binary data.

### Reporting extensions

| Option | stdout | stderr |
|---|---|---|
| Default or `--quiet` | JXL only for output `-` | Existing status or minimal diagnostics |
| `--stats` | JXL only for output `-` | Detailed statistics after success, compatible with `-v` |
| `--json` | One UTF-8 JSON line for file output only | Actionable warnings and errors |

Both report flags conflict with each other and `--quiet`. JSON also conflicts
with verbose mode and binary stdout. The CLI rejects these combinations
before reading stdin. Reports follow file commit or stdout flush. A failed
report write exits 1 and leaves completed output intact. See the
[schema and timing definitions](../README.md#reports).

## Flags implemented with cjxl semantics

`-h` groups the primary spellings below. `--help` adds usage details.
For multiword names, hyphens and underscores are aliases. For example,
`--strip-alpha` and `--strip_alpha` set the same option, with the same
bounds and duplicate checks. The convention applies to names only.

| Flag | cjxl meaning | jixel-cli status |
|------|--------------|------------------|
| `-d, --distance <0.0..25.0>` | 0 = lossless; unset default: 1.0 (JPEG/GIF input: 0) | ✓ full parity, incl. the JPEG/GIF default |
| `-q, --quality <0..100>` | mapped to distance; 100 = lossless; exclusive with `-d` | ✓; q≥100 routes to the lossless path (jixel's *internal* curve ends at d=0.05 for q100 — the CLI enforces libjxl's q100=lossless contract) |
| `-e, --effort <1..10>` (default 7) | 10 discrete speed tiers | ✓ mapped onto all six jixel tiers: 1 UltraFast, 2–3 Fastest, 4–7 Fast (jixel's `#[default]`), 8 Medium, 9 Slow, 10 ExtraSlow. Monotonic (a higher effort never picks a faster tier) and default-preserving (effort 7 = jixel default). `--allow_expert_options`/effort 11 unsupported |
| `-V, --version` | print version, exit 0 | ✓ |
| `--quiet` (no short!) | minimal printing | ✓ |
| `-v, --verbose` (repeatable) | extra info | ✓ (counted) |
| `--strip_alpha <-1\|0\|1\|2>` | -1 encoder chooses (lossy: strip if empty; lossless: keep), 0 keep, 1 strip, 2 strip-if-opaque | ✓ incl. the empty-alpha scan |
| `-p, --progressive` | flag | ✓; like cjxl it also disables `patches` when unspecified |
| `--progressive_dc <0\|1>` | number of progressive-DC frames (-1/0/1/2) | ✓ partial: jixel exposes a bool (progressive DC frame on/off), not cjxl's -1..2 frame count; `1` = on, `0`/unset = off (matches jixel's default). Lossy varDCT-only (XYB frames without alpha). The finer cjxl `1`/`2` distinction maps to `--progressive_dc_levels` |
| `--group_order <0\|1>` | 0 scanline, 1 center-first (default 0) | ✓ via `--group_order <scanline\|center-first\|diagonals>`; `diagonals` is a jixel extension (no cjxl equivalent) |
| `-m, --modular <0\|1>` | 0 VarDCT, 1 Modular (lossy) | ✓; extension value `2`/`auto` = jixel's both-arms heuristic |
| `-j, --lossless_jpeg <0\|1>` (default 1 for JPEG magic) | implicit JPEG transcode; forced off for non-JPEG; error if combined with non-zero distance | ✓ JPEG detected by FFD8, including stdin. Effort sets entropy search speed. |
| `--allow_jpeg_reconstruction <0\|1>` | store/drop JBRD reconstruction box | ✓ Disabling reconstruction yields a bare stream for `rgb.jpg`. Source metadata can still require a container. |
| `--num_threads <-1\|0\|N>` | -1 machine default, 0 no MT | ✓ 0 maps to one worker, including fast lossless. Both `--num_threads -1` and `--num_threads=-1` work. |
| `--faster_decoding <0..4>` | decode-speed vs density | ✓ mapped to jixel's 3 levels: 0→Slow, 1–2→Fast, 3–4→Fastest (lossless only, same as jixel) |
| `--patches <0\|1>` | encoder chooses default | ✓ default = enabled, auto-disabled with `--progressive` (cjxl rule) |
| `--dots <0\|1>` | encoder chooses default (default: off) | ✓ maps to jixel 0.3.4 `EncodeConfig::dots`; `--dots=1` turns it on. Needs the `splines` Cargo feature (enabled here) and takes effect at effort 9-10 |
| `--intensity_target <nits>` | 0 = auto | ✓ |
| `--container <0\|1>` | 1 forces container | accepts `0`/unset only; `1` **errors**: jixel has no force-container API (metadata auto-switches to container exactly like cjxl's forced promotion) |
| Exit codes | 0 ok/help/version, 1 parse/arg/run errors | ✓ (clap's default 2 is remapped to 1) |
| Status lines | `Encoding [VarDCT\|Modular\|JPEG, dX.ddd\|lossless\|lossless transcode, effort: N]`, `Compressed to N bytes (x.xxx bpp).`, `Using N threads, average speed: X MP/s.` | ✓ reproduced. `--fast-lossless` prints `Encoding [Modular, lossless, fast-lossless]` and omits the thread count. |

JPEG transcoding rejects `--icc-profile`, `--orientation`, explicit
`--color-space` (including `srgb`), `--exif`, `--xmp` and `--gain-map`.
Use `-j 0` to encode decoded pixels without original JPEG reconstruction.
For lossy options also choose a positive distance or quality below 100.

## jixel-only extensions (no cjxl equivalent — not compared)

`--lossless` (alias of `-d 0`), `--fast-lossless`, `--splines`,
`--learned-rate <0\|1>`, `--arbiter <ssimulacra2\|cvvdp>`,
`--coding-transform <xyb\|ycbcr\|rgb>`,
`--progressive_dc_levels <LEVELS>`,
`--color-space <srgb\|srgb-linear\|display-p3\|bt2020-pq\|bt2020-hlg>`,
`--icc-profile <FILE>`, `--orientation <1-8>`.

`--learned-rate` is the switch for jixel's learned rate pricing
(`EncodeConfig::learned_rate`, default on, `Speed::Slow` only). cjxl has no such
flag, so it is a jixel-only extension.

`--arbiter <ssimulacra2|cvvdp>` selects the perceptual metric the lossy encoder
tunes its decisions for (jixel 0.4.1 `Arbiter` + `EncodeConfig::with_arbiter`;
default `ssimulacra2`). `cvvdp` uses the new `cvvdp-lite` dependency and
additionally drives a closed-loop judge on the reconstructed XYB image, so it
requires the XYB `--coding-transform`. cjxl exposes no metric selector
(`-x` has none), and there is no `butteraugli` value.

`--coding-transform <xyb|ycbcr|rgb>` selects the color transform lossy frames
are coded in (jixel `EncodeConfig::with_coding_transform`; default `xyb`).
cjxl has no equivalent switch - libjxl always codes VarDCT in XYB.

Non-default values of both flags are **lossy-only** and are rejected when they
cannot take effect: with `--lossless` / `-d 0` / `-q 100`, with
`--fast-lossless`, and on the lossless-JPEG-transcode path. `--arbiter` also
only changes the output at effort 9-10 (`Speed::Slow`), matching
`--learned-rate`: at efforts 1-8 the faster tiers never consult the metric, so
the streams are byte-identical.

`--progressive_dc <0|1>` (jixel 0.4.2 `EncodeConfig::progressive_dc`) turns on
the lossy VarDCT progressive DC frame. `--progressive_dc_levels <LEVELS>`
(jixel-only) limits how many squeeze levels that frame keeps (finest first; each
level halves the preview resolution); unset squeezes to an 8x8 preview, and it
requires `--progressive_dc=1`. `--group_order <scanline|center-first|diagonals>`
(jixel 0.4.2 `GroupOrder`) selects the codestream order of the lossy VarDCT
groups. Enabling progressive DC, setting its levels or choosing a non-default group order requires lossy pixel encoding. Explicit --progressive_dc 0 is accepted for lossless pixels and JPEG transcoding; fast lossless rejects the option even when set to 0. The default group order is accepted in all modes.

`--exif <FILE>` and `--xmp <FILE>` embed raw EXIF/TIFF and XMP payloads in
`Exif` / `xml ` container boxes on both pixel paths. Use TIFF bytes without
an offset or APP1 prefix and the original XML packet without a box header.
The CLI passes these bytes to `EncodeConfig` or `FlMeta` unchanged. Either
sidecar forces a container. Automatic metadata extraction is outside this mode.

`--gain-map <FILE>` attaches an HDR gain map (jixel `GainMap`, `IsoGainMap`,
`GainMapFloats`). The gain map image is loaded like the primary input, encoded
as its own JPEG XL codestream, and shipped in a `jhgm` container box with
ISO 21496-1 metadata. Requires the primary input to be encoded via the pixel
path (not JPEG lossless transcode, not `--fast-lossless`). Companion flags
`--gain-map-alternate-color-space`, `--gain_map_alternate_icc_profile`,
`--gain_map_min`, `--gain_map_max`, `--base_hdr_headroom`,
`--alternate_hdr_headroom` and `--gain-map-lossless` tune the gain map's
metadata and encoding. cjxl has no such flag.

Note: cjxl expresses color hints as `-x color_space=...` / `-x icc_pathname=...`;
jixel-cli exposes dedicated flags instead. The cjxl `-x` shorthand names
(`sRGB`, `DisplayP3`, `Rec2100PQ`, `Rec2100HLG`) correspond to `srgb`,
`display-p3`, `bt2020-pq`, `bt2020-hlg`; **`Adobe98`/`ProPhoto` have no jixel
preset** and are rejected.

## cjxl flags with a jixel API this CLI does not yet expose

These have an upstream counterpart but no jixel-cli switch yet. They are not
accepted, and an unknown flag is not silently ignored either - it exits 1.

| cjxl flag | jixel API | Notes |
|-----------|-----------|-------|
| `--progressive_ac`, `--qprogressive_ac` | `progressive_passes: Option<u32>`, `progressive_shifts: Option<Vec<u32>>` | jixel takes a pass count or an explicit per-pass coefficient-shift schedule; cjxl's two AC shift knobs are a coarser projection onto it. (`--progressive_dc` is exposed separately, see the implemented-flag table.) |
| `--compress_boxes`, `--brotli_effort` | `brotli_compression: Option<Arc<dyn BrotliCompression>>` | jixel's hook is for Brotli-compressing EXIF/XMP (`brob`) boxes with a caller-provided compressor; cjxl's effort number and general box policy have no direct equivalent |
| `--min_nits`, `--relative_to_max_display`, `--linear_below` | `min_nits`, `relative_to_max_display`, `linear_below` | Tone-mapping fields exist; only `--intensity_target` is exposed |

## cjxl flags deliberately absent (no jixel API)

`-a/--alpha_distance`, `--center_x/--center_y`,
`--dec-hints (-x)`, `--photon_noise_iso`,
`--resampling/--ec_resampling`, `--epf`, `--gaborish`, `--noise`,
`--keep_invisible`, `--premultiply`, `--override_bitdepth`,
`--upsampling_mode`, `--already_downsampled`, `--responsive (-R)`,
all modular tuning (`-I`, `-C`, `-g`, `-P`, `-E`, `-X`, `-Y`,
`--modular_palette_colors`, `--modular_lossy_palette`),
`--codestream_level`, `--buffering`, `--output_mode`, `--streaming_input/output`,
`--disable_output`, `--num_reps`, `--frame_indexing`,
`--jpeg_reconstruction_cfl`, `--allow_expert_options`,
`--disable_perceptual_optimizations`.

Note: `--streaming_input/output` (true streaming encode/decode) is distinct
from the `-` stdin/stdout pipes above — `-` still buffers the whole image in
memory and encodes it as one shot, exactly like a file input.

Passing an unknown flag exits 1 with clap's message (never silently ignored).

## Input-format note

cjxl reads PNG/JPEG/GIF/PNM (+APNG) and JXL; jixel-cli reads whatever the
`image` crate decodes (PNG, JPEG, GIF, BMP, TIFF, WebP, EXR, HDR, …) plus
JXL via `jxl-oxide` (decoded to pixels, first frame only; no JXL transcode
path), but not PPM/PGM/PNM — raw PNM has no decoder here, and `-x` color
hints are the main use case for it in cjxl.

## Known behavioral differences (jixel library limits)

* Float inputs (EXR/HDR): lossy **and** lossless are supported. `-d 0` /
  `-q 100` / `--lossless` route to jixel's `encode_f32_lossless_rgba`, which
  stores each sample's IEEE-754 bits as a modular channel (RGB and RGBA,
  verified bit-exact). That path is v1-limited to **finite, non-negative**
  samples; NaN, infinity or negative values are rejected by the library with
  `f32 lossless v1 supports only finite non-negative values`. f16 input is
  lossy-only (jixel routes lossless only for 32-bit float).
* 32-bit float output requires codestream level 10, so float lossless files
  are emitted in container form.
* Effort granularity: 6 jixel tiers for 10 cjxl levels, not 10 distinct tiers.
  The mapping is monotonic and lands effort 7 on jixel's default `Speed::Fast`;
  the tiers jixel cannot express as a separate cjxl level are shared between
  neighbouring efforts (4–7 all map to `Fast`).
* `--faster_decoding`: 3 levels, not 5.
* Container cannot be forced (`--container=1` errors).
* Defaults: where jixel's `EncodeConfig::default()` differs from cjxl, the CLI
  follows cjxl. Notably jixel's `patches` default is off, while the CLI enables
  patches by default (auto-disabled with `--progressive`, as cjxl). The
  jixel-side defaults (`--learned-rate` on, `--arbiter ssimulacra2`,
  `--coding-transform xyb`, `--group_order scanline`, `--progressive_dc` off)
  are used as-is. Full tables in [docs/default-settings.md](<default-settings.md>).

## `--fast-lossless` (jixel extension)

The CLI passes the thread limit via `FlMeta` for every color preset. Small
images can use fewer workers. A single 256 × 256 group runs on the calling
thread. The default summary omits the thread count. Detailed reports give the configured limit.

| Options | Fast lossless behavior |
|---|---|
| `--strip_alpha`, `--color-space`, `--icc-profile`, `--orientation`, `--num_threads` | supported |
| `-d`, `-q`, `--lossless`, `-e`, `-m`, `-p`, `--patches`, `--splines`, `--dots` | rejected |
| Nonzero `--faster_decoding` or `--intensity_target` | rejected |
| `--exif`, `--xmp` | supplied sidecars supported |
| `--gain-map` | rejected by the CLI |
| `--progressive_dc`, `--progressive_dc_levels`, non-default `--group_order`, `--arbiter` or `--coding-transform` | rejected |
