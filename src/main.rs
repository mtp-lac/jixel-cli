//! jixel-cli - Command-line JPEG XL encoder using the jixel library.
//!
//! The interface mirrors libjxl's `cjxl`: same positional arguments
//! (INPUT [OUTPUT]), same flag spellings/semantics for everything jixel's
//! public API can express; see `docs/cjxl-alignment.md`.

#![forbid(unsafe_code)]

mod cli;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::DynamicImage;
use jixel::{
    EncodeConfig, FlMeta, GainMap, GainMapFloats, IsoGainMap, JpegTranscodeConfig,
    Orientation, distance_from_quality, encode_jpeg_lossless_with_config,
};
use jxl_oxide::integration::JxlDecoder;

use cli::{Args, ModularArg};

fn main() {
    let args = match Args::try_parse() {
        Ok(a) => a,
        Err(e) => {
            // cjxl: parse errors exit 1; help/version exit 0.
            let _ = e.print();
            std::process::exit(if e.use_stderr() { 1 } else { 0 });
        }
    };
    if let Err(err) = run(&args) {
        // Report the error without panicking if stderr is unwritable:
        // `eprintln!` panics on a stderr write error, and with
        // `panic = "abort"` that would turn an exit-1 error into SIGABRT
        // (e.g. `2> /dev/full`, or a broken stderr pipe).
        let _ = writeln!(std::io::stderr(), "Error: {err:#}");
        std::process::exit(1);
    }
}

struct Coding {
    /// lossless JPEG transcode mode (cjxl's default for JPEG inputs)
    lossless_jpeg: bool,
    /// pixel-path lossless (resolved distance == 0)
    lossless: bool,
    /// resolved visual distance for the lossy pixel path
    distance: f32,
}

fn resolve_coding(args: &Args, file_bytes: &[u8]) -> Result<Coding> {
    if args.distance.is_some() && args.quality.is_some() {
        bail!("Must not set both --distance and --quality.");
    }
    if args.lossless && (args.distance.is_some() || args.quality.is_some()) {
        bail!("--lossless cannot be combined with --distance/--quality; use --distance=0.");
    }
    args.validate_gain_map()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if args.container == Some(1) {
        bail!(
            "--container=1 is not supported: jixel emits the container format only \
             when metadata requires it (cjxl --container=0 behaviour is the default)."
        );
    }

    // jixel's fast-lossless encoder takes only color metadata + an alpha flag
    // (`encode_fast_lossless`/`encode_fast_lossless_u16`): it has no distance,
    // effort, progressive, patches, decoding-speed, tone-mapping or thread
    // controls. Reject those combinations instead of silently dropping them.
    if args.fast_lossless {
        if args.distance.is_some() || args.quality.is_some() || args.lossless {
            bail!("--fast-lossless cannot be combined with --distance, --quality or --lossless.");
        }
        for (is_set, flag) in [
            (args.progressive, "--progressive"),
            (args.splines, "--splines"),
            (args.dots.is_some(), "--dots"),
            (args.patches.is_some(), "--patches"),
            (args.faster_decoding != 0, "--faster_decoding"),
            (args.intensity_target > 0.0, "--intensity_target"),
            (args.effort.is_some(), "--effort"),
            (args.modular.is_some(), "--modular"),
            (args.num_threads.is_some(), "--num_threads"),
            (args.exif.is_some(), "--exif"),
            (args.xmp.is_some(), "--xmp"),
            (args.gain_map.is_some(), "--gain-map"),
            (!args.arbiter_is_default(), "--arbiter"),
            (!args.coding_transform_is_default(), "--coding-transform"),
            (args.progressive_dc.is_some(), "--progressive_dc"),
            (args.progressive_dc_levels.is_some(), "--progressive_dc_levels"),
            (!args.group_order_is_default(), "--group_order"),
        ] {
            if is_set {
                bail!(
                    "{flag} is not supported with --fast-lossless: jixel's fast-lossless \
                     encoder accepts only color metadata and an alpha channel."
                );
            }
        }
    }

    if args.progressive_dc_levels.is_some() && !args.progressive_dc_enabled() {
        bail!("--progressive_dc_levels requires --progressive_dc=1.");
    }

    let is_jpeg = file_bytes.starts_with(&[0xFF, 0xD8]);
    let is_gif = file_bytes.starts_with(b"GIF87a") || file_bytes.starts_with(b"GIF89a");

    // cjxl: --lossless_jpeg defaults to 1 for JPEG input, forced to 0 otherwise.
    let mut lossless_jpeg = args.lossless_jpeg.map(|v| v == 1).unwrap_or(is_jpeg);
    if !is_jpeg {
        lossless_jpeg = false;
    }
    if args.fast_lossless && is_jpeg && !args.lossless_jpeg.is_some_and(|v| v == 0) {
        bail!("--fast-lossless does not apply to JPEG transcoding; pass --lossless_jpeg=0.");
    }

    // cjxl SetDistanceFromFlags, with quality == 100 mapped to 0.0 (lossless).
    let distance = if args.lossless || args.fast_lossless {
        0.0
    } else if let Some(q) = args.quality {
        if q >= 100.0 {
            0.0
        } else {
            distance_from_quality(q)
        }
    } else if let Some(d) = args.distance {
        d
    } else if is_jpeg || is_gif {
        0.0
    } else {
        1.0
    };

    if lossless_jpeg && distance != 0.0 {
        bail!(
            "Must not set non-zero distance in combination with --lossless_jpeg=1, \
             which is set by default.\nSet --lossless_jpeg=0 to recompress the JPEG as pixels."
        );
    }

    // Lossy-only controls: --arbiter and --coding-transform (jixel 0.4.1),
    // then --progressive_dc, --progressive_dc_levels and --group_order (jixel
    // 0.4.2) all tune the lossy VarDCT path. jixel ignores them at lossless and
    // on the JPEG transcode path, so reject explicit non-default values instead
    // of silently dropping them.
    if !args.arbiter_is_default()
        || !args.coding_transform_is_default()
        || args.progressive_dc_enabled()
        || args.progressive_dc_levels.is_some()
        || !args.group_order_is_default()
    {
        if lossless_jpeg {
            bail!(
                "--arbiter, --coding-transform, --progressive_dc, \
                 --progressive_dc_levels and --group_order do not apply to lossless \
                 JPEG transcoding; pass --lossless_jpeg=0 to recompress the JPEG as \
                 lossy pixels."
            );
        }
        if distance == 0.0 {
            bail!(
                "--arbiter, --coding-transform, --progressive_dc, \
                 --progressive_dc_levels and --group_order only tune lossy encoding \
                 and have no effect at lossless (distance 0); drop them or use a \
                 non-zero distance."
            );
        }
    }

    Ok(Coding {
        lossless_jpeg,
        lossless: distance == 0.0,
        distance,
    })
}

/// A `-` positional means stdin/stdout (pipe support, issue #2).
fn is_dash(path: &PathBuf) -> bool {
    path.as_os_str() == "-"
}

/// Where the encoded JXL bytes go.
#[derive(Debug)]
enum OutputTarget {
    /// Write the bytes to stdout (binary; all status output goes to stderr).
    Stdout,
    /// Write the bytes to a file.
    File(PathBuf),
}

/// Resolve where the output goes.
///
/// * `OUTPUT` of `-` means stdout.
/// * No `OUTPUT` derives `INPUT.jxl` from a file input — except when INPUT
///   is `-` (stdin): no file name can be derived from stdin, so bare
///   `jixel-cli -` is an error asking for an explicit output instead of
///   silently defaulting to stdout.
fn resolve_output(args: &Args) -> Result<OutputTarget> {
    match &args.output {
        Some(p) if is_dash(p) => Ok(OutputTarget::Stdout),
        Some(p) => Ok(OutputTarget::File(p.clone())),
        None => {
            if is_dash(&args.input) {
                bail!(
                    "INPUT is `-` (stdin), so OUTPUT is required: no output file \
                     name can be derived from stdin. Pass an output file or `-` \
                     for stdout, e.g. `jixel-cli - out.jxl` or `jixel-cli - -`."
                );
            }
            let mut p = args.input.clone();
            p.set_extension("jxl");
            Ok(OutputTarget::File(p))
        }
    }
}

/// Display name for the input used in error messages (`-` reads as "stdin").
fn input_display(args: &Args) -> String {
    if is_dash(&args.input) {
        "stdin".to_string()
    } else {
        args.input.display().to_string()
    }
}

/// Read the input image bytes: from stdin when INPUT is `-`, else from file.
///
/// Note on Windows: Rust's `std::io::Stdin` reads via the Win32 `ReadFile`
/// API, not the C runtime stdio, so there is no CRT text-mode CRLF
/// translation to disable — piped stdin is already binary. (Verified on
/// Windows: `run-tests.ps1` pipe cases, 103/103 on 2026-12-09.)
fn read_input(args: &Args) -> Result<Vec<u8>> {
    if is_dash(&args.input) {
        let mut buf = Vec::new();
        std::io::stdin()
            .lock()
            .read_to_end(&mut buf)
            .context("Reading image data failed: stdin")?;
        Ok(buf)
    } else {
        std::fs::read(&args.input)
            .with_context(|| format!("Reading image data failed: {}", args.input.display()))
    }
}

/// True for JPEG XL input: a bare codestream (`0xFF 0x0A`) or an ISO BMFF
/// container starting with the 12-byte JXL signature box.
fn is_jxl(bytes: &[u8]) -> bool {
    const CONTAINER_SIG: [u8; 12] = [
        0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
    ];
    bytes.starts_with(&[0xFF, 0x0A]) || bytes.starts_with(&CONTAINER_SIG)
}

/// Decode image bytes to pixels. JXL is decoded with jxl-oxide (the `image`
/// crate has no JPEG XL decoder); everything else goes through `image`.
fn load_image(bytes: &[u8], context: &str) -> Result<DynamicImage> {
    if is_jxl(bytes) {
        let decoder = JxlDecoder::new(std::io::Cursor::new(bytes))
            .context("initializing JPEG XL decoder")
            .with_context(|| context.to_string())?;
        DynamicImage::from_decoder(decoder)
            .context("decoding JPEG XL image")
            .with_context(|| context.to_string())
    } else {
        image::load_from_memory(bytes).with_context(|| context.to_string())
    }
}

/// Write the encoded JXL bytes: to stdout when OUTPUT is `-` (binary write +
/// flush), else to a file.
///
/// Note on Windows: Rust's `std::io::Stdout` writes via the Win32
/// `WriteFile` API, not the C runtime stdio, so there is no CRT text-mode
/// CRLF translation to disable — piped stdout is already binary. (Verified
/// on Windows: `run-tests.ps1` pipe cases, 103/103 on 2026-12-09.)
fn write_output(target: &OutputTarget, bytes: &[u8]) -> Result<()> {
    match target {
        OutputTarget::Stdout => {
            let stdout = std::io::stdout();
            let mut lock = stdout.lock();
            lock.write_all(bytes)
                .context("Could not write jxl data to stdout")?;
            lock.flush().context("Could not flush stdout")?;
            Ok(())
        }
        OutputTarget::File(p) => std::fs::write(p, bytes)
            .with_context(|| format!("Could not write jxl file: {}", p.display())),
    }
}

fn run(args: &Args) -> Result<()> {
    let start = Instant::now();

    let out_target = resolve_output(args)?;
    let file_bytes = read_input(args)?;
    let coding = resolve_coding(args, &file_bytes)?;

    if !args.quiet {
        eprintln!("JPEG XL encoder jixel-cli {}", env!("CARGO_PKG_VERSION"));
    }

    // ---- cjxl JPEG lossless transcode path ----
    if coding.lossless_jpeg {
        if args.gain_map.is_some()
            || args.exif.is_some()
            || args.xmp.is_some()
            || args.gain_map_alternate_color_space.is_some()
            || args.gain_map_alternate_icc_profile.is_some()
        {
            bail!(
                "Gain map, EXIF and XMP metadata are not supported with JPEG \
                 lossless transcoding; use --lossless_jpeg=0 to encode pixels."
            );
        }
        if args.lossless_jpeg.is_none() && !args.quiet {
            eprintln!(
                "Note: Implicit-default for JPEG is lossless-transcoding. \
                 To silence this message, set --lossless_jpeg=(1|0)."
            );
        }
        if !args.quiet {
            eprintln!(
                "Encoding [JPEG, lossless transcode, effort: {}]",
                args.effort()
            );
        }
        let tcfg = JpegTranscodeConfig::default()
            .with_jpeg_reconstruction(args.allow_jpeg_reconstruction == 1)
            .with_num_threads(args.thread_count());
        let jxl_bytes = encode_jpeg_lossless_with_config(&file_bytes, &tcfg)
            .context("JPEG transcode failed")?;
        write_output(&out_target, &jxl_bytes)?;
        if !args.quiet {
            print_compressed(&jxl_bytes, 0, start.elapsed(), Some(args.thread_count()));
        }
        return Ok(());
    }

    let img = load_image(
        &file_bytes,
        &format!("Getting pixel data failed: {}", input_display(args)),
    )?;
    let pixels = (img.width() as usize) * (img.height() as usize);

    if args.verbose > 0 {
        eprintln!(
            "Read {}x{} image, {} bytes",
            img.width(),
            img.height(),
            file_bytes.len()
        );
    }

    // Alpha stripping per cjxl --strip_alpha semantics.
    let strip = match args.strip_alpha {
        0 => false,
        1 => img.has_alpha(),
        2 => img.has_alpha() && alpha_is_opaque(&img),
        // -1: strip if empty for lossy, keep for lossless
        _ => img.has_alpha() && !coding.lossless && alpha_is_opaque(&img),
    };

    let jxl_bytes = if args.fast_lossless {
        if !args.quiet {
            // No effort/thread knobs exist on this encoder; do not imply any.
            eprintln!("Encoding [Modular, lossless, fast-lossless]");
        }
        let meta = fl_meta(args)?;
        encode_fast_lossless_dynamic(&img, strip, &meta)
            .with_context(|| format!("Fast-lossless encode failed: {}", input_display(args)))?
    } else {
        let mode = match (coding.lossless, args.modular()) {
            (true, _) => "Modular",
            (false, ModularArg::Modular) => "Modular",
            _ => "VarDCT",
        };
        if !args.quiet {
            let dist = if coding.lossless {
                "lossless".to_string()
            } else {
                format!("d{:.3}", coding.distance)
            };
            eprintln!("Encoding [{mode}, {dist}, effort: {}]", args.effort());
        }
        if (args.splines
            || args.dots_enabled()
            || matches!(args.modular(), ModularArg::Auto | ModularArg::Modular))
            && args.effort() < 9
            && !args.lossless
            && !args.quiet
        {
            eprintln!("WARNING: splines, dots and lossy modular arms take effect at effort 9 or 10.");
        }
        let config = encode_config(args, &coding)?;
        encode_image_dynamic(&img, &config, strip)
            .with_context(|| format!("EncodeImageJXL() failed: {}", input_display(args)))?
    };

    write_output(&out_target, &jxl_bytes)?;

    if !args.quiet {
        let threads = if args.fast_lossless {
            None
        } else {
            Some(args.thread_count())
        };
        print_compressed(&jxl_bytes, pixels, start.elapsed(), threads);
    }
    Ok(())
}

fn encode_config(args: &Args, coding: &Coding) -> Result<EncodeConfig> {
    let mut config = EncodeConfig::default()
        .with_lossless(coding.lossless)
        .with_speed(args.speed())
        .with_decoding_speed(args.decoding_speed())
        .with_progressive(args.progressive)
        .with_patches(args.patches.map(|p| p == 1).unwrap_or(!args.progressive))
        .with_splines(args.splines)
        .with_dots(args.dots_enabled())
        .with_learned_rate(args.learned_rate_enabled())
        .with_color_encoding(args.color_space.to_color_encoding());
    if !coding.lossless {
        config = config
            .with_distance(coding.distance)
            .with_lossy_modular(args.modular().into())
            .with_arbiter(args.arbiter.into())
            .with_coding_transform(args.coding_transform.into())
            .with_progressive_dc(args.progressive_dc_enabled())
            .with_group_order(args.group_order.into());
        if let Some(levels) = args.progressive_dc_levels {
            config = config.with_progressive_dc_levels(levels);
        }
    }
    if let Some(path) = &args.icc_profile {
        let profile = std::fs::read(path)
            .with_context(|| format!("Failed to read ICC profile: {}", path.display()))?;
        config = config.with_icc_profile(profile);
    }
    if let Some(v) = args.orientation {
        config = config
            .with_orientation(Orientation::from_exif(v).context("Invalid orientation value")?);
    }
    if args.intensity_target > 0.0 {
        config = config.with_intensity_target(args.intensity_target);
    }

    // EXIF / XMP metadata embedding (forces container form).
    if let Some(path) = &args.exif {
        let exif_bytes = std::fs::read(path)
            .with_context(|| format!("Failed to read EXIF file: {}", path.display()))?;
        config = config.with_exif(exif_bytes);
    }
    if let Some(path) = &args.xmp {
        let xmp_bytes = std::fs::read(path)
            .with_context(|| format!("Failed to read XMP file: {}", path.display()))?;
        config = config.with_xmp(xmp_bytes);
    }

    // HDR gain map attachment (forces container form).
    if let Some(gm_path) = &args.gain_map {
        config = config.with_gain_map(build_gain_map(args, gm_path)?);
    }

    Ok(config.with_num_threads(args.thread_count()))
}

/// Load the gain-map image and construct a `GainMap` with ISO 21496-1 metadata
/// from the CLI's float parameters.
fn build_gain_map(args: &Args, gm_path: &PathBuf) -> Result<GainMap> {
    let gm_bytes = std::fs::read(gm_path)
        .with_context(|| format!("Failed to read gain map file: {}", gm_path.display()))?;
    let gm_img = load_image(
        &gm_bytes,
        &format!("Failed to load gain map image: {}", gm_path.display()),
    )?;

    let (width, height) = (gm_img.width() as usize, gm_img.height() as usize);

    // Build ISO 21496-1 metadata from the float parameters.
    let floats = GainMapFloats {
        min: [args.gain_map_min.unwrap_or(0.0); 3],
        max: [args.gain_map_max.unwrap_or(2.0); 3],
        base_hdr_headroom: args.base_hdr_headroom.unwrap_or(0.0),
        alternate_hdr_headroom: args.alternate_hdr_headroom.unwrap_or(2.0),
        ..Default::default()
    };
    let iso = IsoGainMap::from_floats(&floats)
        .map_err(|e| anyhow::anyhow!("Invalid gain map parameters: {e}"))?;

    let alternate_color_encoding = args
        .gain_map_alternate_color_space
        .map(|cs| cs.to_color_encoding());

    let alternate_icc_profile = args
        .gain_map_alternate_icc_profile
        .as_ref()
        .map(|p| std::fs::read(p))
        .transpose()
        .with_context(|| {
            args.gain_map_alternate_icc_profile
                .as_ref()
                .map(|p| format!("Failed to read alternate ICC profile: {}", p.display()))
                .unwrap_or_default()
        })?;

    // Dispatch on the gain map's pixel format.
    let gain_map = match &gm_img {
        DynamicImage::ImageRgb8(buf) => {
            GainMap::rgb8(buf.as_raw().to_vec(), width, height, iso)
        }
        DynamicImage::ImageRgba8(buf) => {
            let rgb = drop_alpha(buf.as_raw());
            GainMap::rgb8(rgb, width, height, iso)
        }
        DynamicImage::ImageLuma8(buf) => {
            GainMap::gray8(buf.as_raw().to_vec(), width, height, iso)
        }
        DynamicImage::ImageLumaA8(buf) => {
            let luma: Vec<u8> = buf
                .as_raw()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| p[0])
                .collect();
            GainMap::gray8(luma, width, height, iso)
        }
        DynamicImage::ImageRgb16(buf) => {
            GainMap::rgb16(buf.as_raw().to_vec(), 16, width, height, iso)
        }
        DynamicImage::ImageRgba16(buf) => {
            let rgb = drop_alpha(buf.as_raw());
            GainMap::rgb16(rgb, 16, width, height, iso)
        }
        DynamicImage::ImageLuma16(buf) => {
            GainMap::gray16(buf.as_raw().to_vec(), 16, width, height, iso)
        }
        DynamicImage::ImageLumaA16(buf) => {
            let luma: Vec<u16> = buf
                .as_raw()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| p[0])
                .collect();
            GainMap::gray16(luma, 16, width, height, iso)
        }
        other => bail!("unsupported gain map pixel format: {:?}", other.color()),
    };

    let mut gm = gain_map;
    if let Some(enc) = alternate_color_encoding {
        gm = gm.with_alternate_color_encoding(enc);
    }
    if let Some(icc) = alternate_icc_profile {
        gm = gm.with_alternate_icc_profile(icc);
    }
    if args.gain_map_lossless {
        gm = gm.with_lossless(true);
    }

    Ok(gm)
}

/// Standard encoder path (VarDCT lossy / modular lossless) for all pixel formats.
fn encode_image_dynamic(
    img: &DynamicImage,
    config: &EncodeConfig,
    strip_alpha: bool,
) -> Result<Vec<u8>> {
    let width = img.width() as usize;
    let height = img.height() as usize;

    let bytes = match img {
        DynamicImage::ImageLuma8(buf) => {
            jixel::encode_image_gray(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageLumaA8(buf) => {
            if strip_alpha {
                let luma: Vec<u8> = buf
                    .as_raw()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| p[0])
                    .collect();
                jixel::encode_image_gray(&luma, width, height, config)?
            } else {
                jixel::encode_image_gray_alpha(buf.as_raw(), width, height, config)?
            }
        }
        DynamicImage::ImageRgb8(buf) => jixel::encode_image(buf.as_raw(), width, height, config)?,
        DynamicImage::ImageRgba8(buf) => {
            if strip_alpha {
                let rgb = drop_alpha(buf.as_raw());
                jixel::encode_image(&rgb, width, height, config)?
            } else {
                jixel::encode_image_with_alpha(buf.as_raw(), width, height, config)?
            }
        }
        DynamicImage::ImageLuma16(buf) => {
            jixel::encode_image_gray_16bit(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageLumaA16(buf) => {
            if strip_alpha {
                let luma: Vec<u16> = buf
                    .as_raw()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| p[0])
                    .collect();
                jixel::encode_image_gray_16bit(&luma, width, height, config)?
            } else {
                jixel::encode_image_gray_alpha_16bit(buf.as_raw(), width, height, config)?
            }
        }
        DynamicImage::ImageRgb16(buf) => {
            jixel::encode_image_16bit(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageRgba16(buf) => {
            if strip_alpha {
                let rgb = drop_alpha(buf.as_raw());
                jixel::encode_image_16bit(&rgb, width, height, config)?
            } else {
                jixel::encode_image_with_alpha_16bit(buf.as_raw(), width, height, config)?
            }
        }
        // jixel encodes f32 losslessly (finite, non-negative samples only) via
        // encode_f32_lossless_rgba; the guard lives in the library.
        DynamicImage::ImageRgb32F(buf) => {
            jixel::encode_image_f32(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageRgba32F(buf) => {
            if strip_alpha {
                let rgb = drop_alpha(buf.as_raw());
                jixel::encode_image_f32(&rgb, width, height, config)?
            } else {
                jixel::encode_image_with_alpha_f32(buf.as_raw(), width, height, config)?
            }
        }
        // DynamicImage is #[non_exhaustive]; refuse to silently re-quantize
        // any pixel format the encoder cannot handle natively.
        other => bail!("unsupported pixel format: {:?}", other.color()),
    };
    Ok(bytes)
}

/// Fast-lossless path. Only integer formats are supported by this encoder.
fn encode_fast_lossless_dynamic(
    img: &DynamicImage,
    strip_alpha: bool,
    meta: &FlMeta,
) -> Result<Vec<u8>> {
    let width = img.width() as usize;
    let height = img.height() as usize;

    let bytes = match img {
        DynamicImage::ImageLuma8(buf) => jixel::encode_fast_lossless(
            buf.as_raw(),
            width,
            height,
            jixel::ColorSpace::Gray,
            false,
            meta,
        )?,
        DynamicImage::ImageLumaA8(buf) => {
            if strip_alpha {
                let luma: Vec<u8> = buf
                    .as_raw()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| p[0])
                    .collect();
                jixel::encode_fast_lossless(
                    &luma,
                    width,
                    height,
                    jixel::ColorSpace::Gray,
                    false,
                    meta,
                )?
            } else {
                jixel::encode_fast_lossless(
                    buf.as_raw(),
                    width,
                    height,
                    jixel::ColorSpace::Gray,
                    true,
                    meta,
                )?
            }
        }
        DynamicImage::ImageRgb8(buf) => jixel::encode_fast_lossless(
            buf.as_raw(),
            width,
            height,
            jixel::ColorSpace::Rgb,
            false,
            meta,
        )?,
        DynamicImage::ImageRgba8(buf) => {
            if strip_alpha {
                let rgb = drop_alpha(buf.as_raw());
                jixel::encode_fast_lossless(
                    &rgb,
                    width,
                    height,
                    jixel::ColorSpace::Rgb,
                    false,
                    meta,
                )?
            } else {
                jixel::encode_fast_lossless(
                    buf.as_raw(),
                    width,
                    height,
                    jixel::ColorSpace::Rgb,
                    true,
                    meta,
                )?
            }
        }
        DynamicImage::ImageLuma16(buf) => jixel::encode_fast_lossless_u16(
            buf.as_raw(),
            width,
            height,
            jixel::ColorSpace::Gray,
            false,
            16,
            meta,
        )?,
        DynamicImage::ImageLumaA16(buf) => {
            if strip_alpha {
                let luma: Vec<u16> = buf
                    .as_raw()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| p[0])
                    .collect();
                jixel::encode_fast_lossless_u16(
                    &luma,
                    width,
                    height,
                    jixel::ColorSpace::Gray,
                    false,
                    16,
                    meta,
                )?
            } else {
                jixel::encode_fast_lossless_u16(
                    buf.as_raw(),
                    width,
                    height,
                    jixel::ColorSpace::Gray,
                    true,
                    16,
                    meta,
                )?
            }
        }
        DynamicImage::ImageRgb16(buf) => jixel::encode_fast_lossless_u16(
            buf.as_raw(),
            width,
            height,
            jixel::ColorSpace::Rgb,
            false,
            16,
            meta,
        )?,
        DynamicImage::ImageRgba16(buf) => {
            if strip_alpha {
                let rgb = drop_alpha(buf.as_raw());
                jixel::encode_fast_lossless_u16(
                    &rgb,
                    width,
                    height,
                    jixel::ColorSpace::Rgb,
                    false,
                    16,
                    meta,
                )?
            } else {
                jixel::encode_fast_lossless_u16(
                    buf.as_raw(),
                    width,
                    height,
                    jixel::ColorSpace::Rgb,
                    true,
                    16,
                    meta,
                )?
            }
        }
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => {
            bail!("fast_lossless does not support float images; use --lossless (-d 0)");
        }
        other => bail!(
            "fast_lossless: unsupported pixel format: {:?}",
            other.color()
        ),
    };
    Ok(bytes)
}

/// True when every alpha sample is at full opacity.
fn alpha_is_opaque(img: &DynamicImage) -> bool {
    match img {
        DynamicImage::ImageRgba8(b) => b.as_raw().as_chunks::<4>().0.iter().all(|p| p[3] == 255),
        DynamicImage::ImageLumaA8(b) => b.as_raw().as_chunks::<2>().0.iter().all(|p| p[1] == 255),
        DynamicImage::ImageRgba16(b) => b.as_raw().as_chunks::<4>().0.iter().all(|p| p[3] == 65535),
        DynamicImage::ImageLumaA16(b) => {
            b.as_raw().as_chunks::<2>().0.iter().all(|p| p[1] == 65535)
        }
        DynamicImage::ImageRgba32F(b) => b.as_raw().as_chunks::<4>().0.iter().all(|p| p[3] >= 1.0),
        _ => true,
    }
}

/// Drop the 4th channel from interleaved RGBA samples (u8/u16/f32).
fn drop_alpha<T: Copy>(input: &[T]) -> Vec<T> {
    input
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|c| [c[0], c[1], c[2]])
        .collect()
}

/// cjxl-style summary line. `pixels == 0` skips the bpp/speed stats (transcode);
/// `threads == None` omits the thread line (the fast-lossless encoder is
/// single-threaded, so reporting a worker count would be misleading).
fn print_compressed(
    bytes: &[u8],
    pixels: usize,
    elapsed: std::time::Duration,
    threads: Option<usize>,
) {
    if bytes.len() < 100000 {
        eprint!("Compressed to {} bytes ", bytes.len());
    } else {
        eprint!("Compressed to {:.1} kB ", bytes.len() as f64 * 0.001);
    }
    if pixels > 0 {
        let bpp = bytes.len() as f64 * 8.0 / pixels as f64;
        eprintln!("({bpp:.3} bpp).");
        let mps = pixels as f64 / elapsed.as_secs_f64().max(1e-6) * 1e-6;
        match threads {
            Some(n) => eprintln!("Using {n} threads, average speed: {mps:.1} MP/s."),
            None => eprintln!("Average speed: {mps:.1} MP/s."),
        }
    } else {
        eprintln!();
    }
}

fn fl_meta(args: &Args) -> Result<FlMeta> {
    let mut meta = args.color_space.to_fl_meta();
    if let Some(path) = &args.icc_profile {
        meta.icc = Some(
            std::fs::read(path)
                .with_context(|| format!("Failed to read ICC profile: {}", path.display()))?,
        );
    }
    if let Some(v) = args.orientation {
        meta.orientation = Orientation::from_exif(v).context("Invalid orientation value")?;
    }
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn parse(argv: &[&str]) -> Args {
        Args::try_parse_from(argv).expect("test argv parses")
    }

    #[test]
    fn output_defaults_to_input_jxl() {
        let args = parse(&["jixel-cli", "photo.png"]);
        assert!(
            matches!(resolve_output(&args), Ok(OutputTarget::File(p)) if p == PathBuf::from("photo.jxl"))
        );
    }

    #[test]
    fn dash_output_means_stdout() {
        let args = parse(&["jixel-cli", "photo.png", "-"]);
        assert!(matches!(resolve_output(&args), Ok(OutputTarget::Stdout)));
    }

    #[test]
    fn dash_input_with_file_output() {
        let args = parse(&["jixel-cli", "-", "out.jxl"]);
        assert!(
            matches!(resolve_output(&args), Ok(OutputTarget::File(p)) if p == PathBuf::from("out.jxl"))
        );
    }

    #[test]
    fn dash_input_with_dash_output() {
        let args = parse(&["jixel-cli", "-", "-"]);
        assert!(matches!(resolve_output(&args), Ok(OutputTarget::Stdout)));
    }

    #[test]
    fn bare_dash_input_errors() {
        let args = parse(&["jixel-cli", "-"]);
        let err = resolve_output(&args).expect_err("bare `jixel-cli -` must fail");
        assert!(
            err.to_string().contains("OUTPUT is required"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn input_display_names_stdin() {
        let args = parse(&["jixel-cli", "-", "-"]);
        assert_eq!(input_display(&args), "stdin");
        let args = parse(&["jixel-cli", "photo.png"]);
        assert_eq!(input_display(&args), "photo.png");
    }

    fn test_dir() -> PathBuf {
        let dir = std::env::temp_dir().join("jixel-cli-stdin-stdout-test");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn read_input_from_file() {
        let path = test_dir().join("in.bin");
        std::fs::write(&path, [0x89u8, 0x50, 0x4E, 0x47]).unwrap();
        let args = parse(&["jixel-cli", path.to_str().unwrap()]);
        assert_eq!(read_input(&args).unwrap(), [0x89u8, 0x50, 0x4E, 0x47]);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn write_output_to_file_round_trips() {
        let path = test_dir().join("out.jxl");
        let _ = std::fs::remove_file(&path);
        write_output(&OutputTarget::File(path.clone()), b"fake-jxl-bytes").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"fake-jxl-bytes");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn write_output_to_missing_directory_errors() {
        let target = OutputTarget::File(PathBuf::from("/nonexistent-dir-xyz/out.jxl"));
        assert!(write_output(&target, b"x").is_err());
    }

    #[test]
    fn detects_jxl_bare_and_container() {
        assert!(is_jxl(&[0xFF, 0x0A, 0x00]));
        assert!(is_jxl(&[
            0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A
        ]));
        assert!(!is_jxl(&[0xFF, 0xD8, 0xFF])); // JPEG
        assert!(!is_jxl(b"\x89PNG\r\n\x1a\n"));
        assert!(!is_jxl(&[0xFF]));
    }

    #[test]
    fn loads_jxl_input_pixels() {
        let bytes = include_bytes!("../test-images/rgb.jxl");
        let img = load_image(bytes, "test-images/rgb.jxl").expect("JXL fixture decodes");
        assert!(img.width() > 0 && img.height() > 0);
        assert!(img.color().has_color());
    }
}
