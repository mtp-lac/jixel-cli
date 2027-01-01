# jixel-cli - JPEG XL Encoder CLI

Encode images as JPEG XL on Windows and Linux with the
[jixel](https://github.com/awxkee/jixel) encoder library. jixel-cli uses jixel
unmodified and accepts cjxl-style arguments and flags. See the
[compatibility reference](docs/cjxl-alignment.md) for differences from libjxl's
`cjxl`.

## Install

[Download the latest stable release](https://github.com/mtp-lac/jixel-cli/releases/latest).
The current stable download is a Windows x86-64 ZIP. Extract it and add the
folder containing `jixel-cli.exe` to your `PATH`.

On Linux, [build from source](docs/building.md#linux). From a checkout, run
`cargo install --path .` to install `jixel-cli` on your `PATH`. See the
[build instructions](docs/building.md) for requirements on both platforms.

[Nightly builds](https://github.com/mtp-lac/jixel-cli/releases/tag/nightly)
follow `main` and are GitHub prereleases. They are never published to crates.io.

## Quick start

The examples assume `jixel-cli` is on your `PATH`. On Windows you can also use
`jixel-cli.exe`; in PowerShell, use `.\jixel-cli.exe` to run it from the current
folder. On Linux, use `./jixel-cli` for a local executable.

```text
jixel-cli [OPTIONS] INPUT [OUTPUT]
```

```sh
# Encode with the default distance of 1
jixel-cli photo.png photo.jxl

# Preserve pixels losslessly
jixel-cli photo.png photo.jxl -d 0

# Use JPEG-style quality instead of distance
jixel-cli photo.png photo.jxl -q 85

# Transcode JPEG losslessly, with original JPEG reconstruction data
jixel-cli photo.jpg photo.jxl

# Recompress decoded JPEG pixels lossily
jixel-cli photo.jpg photo.jxl -j 0 -d 1.5

# Use the fast lossless encoder for 8-bit or 16-bit integer images
jixel-cli photo.png photo.jxl --fast-lossless --num_threads 4
```

Lower distance means higher quality; `-d 0` is lossless. Distance defaults to
1 for most inputs and 0 for JPEG and GIF. Quality (`-q`) ranges from 0 to 100,
with 100 lossless. Choose either distance or quality for a command.

Effort (`-e`) ranges from 1 to 10 and defaults to 7. Higher effort spends more
encoding time searching for smaller output, but does not guarantee a smaller
file. See [effort and speed tiers](docs/effort.md).

Use `-h` for grouped options or `--help` for details. Multiword options accept
hyphens or underscores, such as `--num-threads` and `--num_threads`.

## Essential behavior

### Output files

Omit `OUTPUT` to change the input extension to `.jxl`: `jixel-cli photo.png`
writes `photo.jxl`. Existing outputs are replaced after the encoded file has
been written and closed. Use `--no-clobber` to require a new destination:

```sh
jixel-cli photo.png new.jxl --no-clobber
```

The CLI rejects an output that points to the input file, including hard links.
**Choose a different output for JXL input.** JXL input is decoded and re-encoded
from its first frame; use `-d 0` to preserve those decoded pixels:

```sh
jixel-cli photo.jxl photo-new.jxl -d 0
```

See [file replacement and pipe behavior](docs/cjxl-alignment.md) for details
about links, concurrent writers and Windows file locks.

### JPEG input

JPEG input defaults to lossless transcoding (`-j 1`), with reconstruction data
enabled so the original JPEG can be recovered. Use `-j 0` to encode decoded
pixels or supply color, orientation, metadata or gain-map overrides. This gives
up original JPEG reconstruction. With `-j 0`, pixels are encoded losslessly
unless you set a positive distance or quality below 100.

See [supported inputs and bit depths](docs/supported-inputs.md) for other formats
and [default settings](docs/default-settings.md) for encoder defaults.

## Pipes

Use `-` for stdin or stdout. When input is stdin, you must specify an output.
Status messages go to stderr, so stdout can carry the JXL bytes.

On Linux:

```sh
jixel-cli photo.png - > photo.jxl
jixel-cli - - < photo.jpg > photo.jxl
```

On Windows, use `cmd /c` for binary redirection:

```powershell
cmd /c "jixel-cli.exe photo.png - > photo.jxl"
cmd /c "jixel-cli.exe - - < photo.jpg > photo.jxl"
```

JPEG from stdin uses the same lossless transcode default as file input.
Encoding buffers the JXL bytes in memory; the CLI has no streaming
encode/decode mode. `--no-clobber` cannot be used with stdout.

## Reports

```sh
# Detailed statistics on stderr
jixel-cli photo.png photo.jxl --stats

# One JSON object on stdout after the file has been saved
jixel-cli photo.png photo.jxl --json
```

`--stats` replaces the usual summary and works with `-v`. `--json` requires
file output and suppresses routine messages. Errors and warnings that need attention
go to stderr. Choose only one of `--stats`, `--json` and `--quiet`. JSON also
conflicts with `-v`. Invalid combinations fail before reading stdin.
Failures exit 1 without a success report. If writing the report itself fails,
the completed output remains in place.

<details>
<summary>JSON schema and timing reference</summary>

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

</details>

## Documentation

| Topic | Reference |
| --- | --- |
| Flags, compatibility differences and advanced options | [cjxl compatibility](docs/cjxl-alignment.md) |
| Input formats and bit depths | [Supported inputs](docs/supported-inputs.md) |
| CLI and library defaults | [Default settings](docs/default-settings.md) |
| Effort, speed tiers and feature availability | [Effort](docs/effort.md) |
| Requirements, building and testing | [Build instructions](docs/building.md) |
| Reproducible Windows benchmarks | [Benchmarks](benchmarks/README.md) |
| CLI changes | [Changelog](CHANGELOG.md) |
| Encoder release notes | [Release notes](docs/release-notes.md) |

## License

BSD-3-Clause OR Apache-2.0 (dual-licensed like jixel). jixel is unmodified.
