# Default settings

The CLI exposes cjxl-compatible defaults; where jixel's own `EncodeConfig` default
differs, the CLI follows cjxl (noted below). The underlying jixel library defaults
are documented in its `EncodeConfig::default()` and related `Default` impls.

## Effective CLI defaults

| Option | Default |
|---|---|
| `--distance` | 1.0 for most inputs, 0.0 for JPEG and GIF. GIF and JPEG with `-j 0` use lossless pixels at 0.0. |
| `--lossless_jpeg` | 1 for JPEG by signature, 0 otherwise |
| `--allow_jpeg_reconstruction` | 1 during JPEG transcoding |
| `--effort` | 7 → jixel `Speed::Fast` |
| `--modular` | VarDCT (`LossyModular::Off`) |
| `--progressive` | off |
| `--progressive_dc` | off |
| `--progressive_dc_levels` | unset (`None`, squeeze to 8x8 preview) |
| `--group_order` | `scanline` |
| `--patches` | on, auto-disabled with `--progressive` (cjxl rule) |
| `--dots` | off |
| `--splines` | off |
| `--learned-rate` | on (jixel default) |
| `--arbiter` | `ssimulacra2` (jixel default) |
| `--coding-transform` | `xyb` (jixel default) |
| `--faster_decoding` | 0 → `DecodingSpeed::Slow` |
| `--strip_alpha` | -1 keeps lossless alpha and removes fully opaque lossy alpha. Gain maps always discard alpha. |
| `--no-clobber` | Off. Replace unrelated files after successful staging. |
| `--stats`, `--json` | Off. The routine summary goes to stderr. |
| `--exif`, `--xmp` | Unset. Both pixel paths accept explicit sidecars. |
| `--num_threads` | -1 (machine parallelism) for all three encoders. 0 and 1 select one worker. |
| `--intensity_target` | 0 (auto) |
| `--color-space` | `srgb` for pixels, including fast lossless. Explicit overrides require `-j 0` for JPEG. |

JPEG transcoding rejects `--icc-profile`, `--orientation`, `--color-space`,
`--exif`, `--xmp` and `--gain-map`. Using `-j 0` gives up original JPEG
reconstruction. Add `-d 1` or a quality below 100 to encode lossy pixels.

## jixel library defaults (`EncodeConfig::default()`)

| Field | Default |
|---|---|
| `distance` | 1.0 |
| `speed` | `Speed::Fast` |
| `decoding_speed` | `DecodingSpeed::Slow` |
| `lossy_modular` | `LossyModular::Off` |
| `arbiter` | `Arbiter::Ssimulacra2` |
| `coding_transform` | `CodingTransform::Xyb` |
| `progressive` / `progressive_dc` | false / false |
| `progressive_dc_levels` | `None` (squeeze to 8x8 preview) |
| `group_order` | `GroupOrder::Scanline` |
| `patches` | false *(CLI turns on by default per cjxl)* |
| `splines` / `dots` | false / false |
| `learned_rate` | true |
| `intensity_target` / `min_nits` | `None` / 0.0 |
| `relative_to_max_display` / `linear_below` | false / 0.0 |
| `fill_invisible` | true |
| `orientation` | `Orientation::Normal` |
| `num_threads` | machine parallel capacity |
| `gain_map` | `None` |

`JpegTranscodeConfig::default()` (the lossless-JPEG path): `jpeg_reconstruction=true`,
`num_threads=1`, `speed=Speed::Fast`. `FlMeta::default()` (the fast-lossless path):
sRGB (D65 / BT.709 / sRGB transfer / Relative intent), `alpha_premultiplied=false`,
`orientation=Normal`, `num_threads` set to available parallelism. The CLI
passes the resolved thread limit to both configurations and sets JPEG
entropy search speed from the effort table. Fast lossless rejects effort.
