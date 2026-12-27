# Supported inputs

PNG, JPEG, GIF, JXL, BMP, TIFF, WebP, EXR, HDR… (anything the `image` crate
decodes, plus JXL; no PNM).

JXL input is detected by content (bare codestream or ISO BMFF container) and
decoded with `jxl-oxide` to pixels before encoding (first frame only; no
animation). There is no JXL-to-JXL bitstream transcode — a JXL input goes
through the normal pixel encode path. Use a distinct output such as
`jixel-cli.exe photo.jxl photo-new.jxl -d 0` to preserve the decoded pixels.
Omitting the output for `photo.jxl` would reuse the source name and fails.
The default distance of 1 can introduce additional loss.

Bit depths: 8/16-bit integer (L, LA, RGB, RGBA) and 32-bit float (RGB/RGBA),
lossy **and** lossless.

Float lossless uses jixel's `encode_f32_lossless_rgba`, which is bit-exact but
v1-limited to finite, non-negative samples; NaN, infinity or negative values
are rejected by the library. Such files need codestream level 10 and are
emitted in container form.
