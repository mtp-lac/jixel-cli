//! jixel-cli - Command-line JPEG XL encoder using the jixel library.
//!
//! The interface mirrors libjxl's `cjxl`: same positional arguments
//! (INPUT [OUTPUT]), same flag spellings/semantics for everything jixel's
//! public API can express; see `docs/cjxl-alignment.md`.

#![forbid(unsafe_code)]

mod cli;
mod report;

use report::Encoded;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::DynamicImage;
use jixel::{
    EncodeConfig, FlMeta, GainMap, GainMapFloats, IsoGainMap, JpegTranscodeConfig, Orientation,
    distance_from_quality, encode_jpeg_lossless_with_config,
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

    // Keep unsupported controls out of the separate fast-lossless path.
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
            (!args.arbiter_is_default(), "--arbiter"),
            (!args.coding_transform_is_default(), "--coding-transform"),
            (args.progressive_dc.is_some(), "--progressive_dc"),
            (
                args.progressive_dc_levels.is_some(),
                "--progressive_dc_levels",
            ),
            (!args.group_order_is_default(), "--group_order"),
            (args.gain_map.is_some(), "--gain-map"),
        ] {
            if is_set {
                bail!("{flag} is not supported with --fast-lossless.");
            }
        }
    }

    if args.progressive_dc_levels.is_some() && !args.progressive_dc_enabled() {
        bail!("--progressive_dc_levels requires --progressive_dc=1.");
    }

    let is_jpeg = file_bytes.starts_with(&[0xFF, 0xD8]);
    let is_gif = file_bytes.starts_with(b"GIF87a") || file_bytes.starts_with(b"GIF89a");

    // cjxl: --lossless_jpeg defaults to 1 for JPEG input, forced to 0 otherwise.
    let lossless_jpeg = is_jpeg && args.lossless_jpeg != Some(0);
    if args.fast_lossless && lossless_jpeg {
        bail!(
            "--fast-lossless requires -j 0 for JPEG input. This disables original JPEG reconstruction."
        );
    }

    if lossless_jpeg {
        for (is_set, flag) in [
            (args.icc_profile.is_some(), "--icc-profile"),
            (args.orientation.is_some(), "--orientation"),
            (args.color_space.is_some(), "--color-space"),
            (args.exif.is_some(), "--exif"),
            (args.xmp.is_some(), "--xmp"),
            (args.gain_map.is_some(), "--gain-map"),
        ] {
            if is_set {
                bail!(
                    "{flag} is not supported during JPEG transcoding. Use -j 0 to encode \
                     pixels instead. This disables original JPEG reconstruction."
                );
            }
        }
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
             the JPEG default.\nUse -j 0 to encode pixels at the requested quality. \
             This disables original JPEG reconstruction."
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
                 JPEG transcoding. Use -j 0 -d 1 for lossy pixels, or -j 0 with \
                 quality below 100. This disables original JPEG reconstruction."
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
fn is_dash(path: &Path) -> bool {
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
/// translation to disable. Piped stdin is already binary.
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
/// CRLF translation to disable. Piped stdout is already binary.
fn write_output(target: &OutputTarget, bytes: &[u8], no_clobber: bool) -> Result<()> {
    match target {
        OutputTarget::Stdout => {
            let stdout = std::io::stdout();
            let mut lock = stdout.lock();
            lock.write_all(bytes)
                .context("Could not write jxl data to stdout")?;
            lock.flush().context("Could not flush stdout")?;
            Ok(())
        }
        OutputTarget::File(path) => {
            let parent = path.parent().unwrap_or(Path::new("."));
            let mut staged = tempfile::NamedTempFile::new_in(parent)
                .with_context(|| format!("Could not stage output: {}", path.display()))?;
            staged
                .write_all(bytes)
                .and_then(|()| staged.flush())
                .with_context(|| format!("Could not write jxl file: {}", path.display()))?;
            // Close before replacement. TempPath cleans up on any rename error.
            let staged = staged.into_temp_path();
            if no_clobber {
                // A competing writer may have won since preflight.
                match staged.persist_noclobber(path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                        bail!("Output '{}' already exists (--no-clobber).", path.display());
                    }
                    Err(e) => Err(e.error)
                        .with_context(|| format!("Could not create output: {}", path.display())),
                }
            } else {
                staged
                    .persist(path)
                    .map_err(|e| e.error)
                    .with_context(|| format!("Could not replace output: {}", path.display()))
            }
        }
    }
}

fn check_output(input: &Path, target: &OutputTarget, no_clobber: bool) -> Result<()> {
    let OutputTarget::File(output) = target else {
        if no_clobber {
            bail!("--no-clobber requires a file destination, not stdout.");
        }
        return Ok(());
    };
    if no_clobber {
        // Inspect the directory entry itself, including dangling symlinks.
        match std::fs::symlink_metadata(output) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(e).with_context(|| format!("Checking output: {}", output.display()));
            }
            Ok(_) => {
                if !is_dash(input) && input.is_file() && output.is_file() {
                    check_distinct(input, output)?;
                }
                bail!(
                    "Output '{}' already exists (--no-clobber).",
                    output.display()
                );
            }
        }
    }
    // Never open a FIFO for comparison or replace a device with a staged file.
    let destination = match std::fs::metadata(output) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        result => result.with_context(|| format!("Checking output: {}", output.display()))?,
    };
    if !destination.is_file() {
        bail!(
            "Output '{}' must be a regular file. Use '-' for stdout.",
            output.display()
        );
    }
    if is_dash(input) {
        return Ok(());
    }
    if !std::fs::metadata(input)
        .with_context(|| format!("Checking input: {}", input.display()))?
        .is_file()
    {
        return Ok(());
    }
    check_distinct(input, output)
}

fn check_distinct(input: &Path, output: &Path) -> Result<()> {
    if same_file::is_same_file(input, output).with_context(|| {
        format!(
            "Comparing input '{}' and output '{}'",
            input.display(),
            output.display()
        )
    })? {
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        bail!(
            "Input '{}' and output '{}' are the same file. Choose a different output, e.g. {stem}-new.jxl.",
            input.display(),
            output.display()
        );
    }
    Ok(())
}

fn run(args: &Args) -> Result<()> {
    let start = Instant::now();

    let out_target = resolve_output(args)?;
    if args.json && matches!(out_target, OutputTarget::Stdout) {
        bail!("--json requires a file destination. Use --stats for binary stdout.");
    }
    check_output(&args.input, &out_target, args.no_clobber)?;
    let file_bytes = read_input(args)?;
    let input_bytes = file_bytes.len();
    let coding = resolve_coding(args, &file_bytes)?;
    let routine = !args.quiet && !args.json && !args.stats;
    if routine {
        eprintln!("JPEG XL encoder jixel-cli {}", env!("CARGO_PKG_VERSION"));
    }
    let encoded = if coding.lossless_jpeg {
        if args.lossless_jpeg.is_none() && routine {
            eprintln!(
                "Note: Implicit-default for JPEG is lossless-transcoding. \
                     To silence this message, set --lossless_jpeg=(1|0)."
            );
        }
        if routine {
            eprintln!(
                "Encoding [JPEG, lossless transcode, effort: {}]",
                args.effort()
            );
        }
        let config = jpeg_config(args);
        Encoded::measure(None, config.num_threads, || {
            encode_jpeg_lossless_with_config(&file_bytes, &config).context("JPEG transcode failed")
        })?
    } else {
        encode_pixels(args, &coding, file_bytes, routine)?
    };
    write_output(&out_target, &encoded.bytes, args.no_clobber)?;
    let elapsed = start.elapsed();
    if args.json || args.stats {
        let report = encoded.report(args, &out_target, &coding, input_bytes, elapsed);
        if args.json {
            report.json()?;
        } else {
            report.stats()?;
        }
    } else if routine {
        let threads = (!args.fast_lossless).then(|| args.thread_count());
        print_compressed(&encoded.bytes, encoded.pixels(), elapsed, threads);
    }
    Ok(())
}

fn encode_pixels(
    args: &Args,
    coding: &Coding,
    file_bytes: Vec<u8>,
    routine: bool,
) -> Result<Encoded> {
    let img = load_image(
        &file_bytes,
        &format!("Getting pixel data failed: {}", input_display(args)),
    )?;

    if args.verbose > 0 {
        writeln!(
            std::io::stderr(),
            "Read {}x{} image, {} bytes",
            img.width(),
            img.height(),
            file_bytes.len()
        )?;
    }
    drop(file_bytes);

    let img = prepare_pixels(img, args.strip_alpha, coding.lossless);

    if args.fast_lossless {
        if routine {
            eprintln!("Encoding [Modular, lossless, fast-lossless]");
        }
        let meta = fl_meta(args)?;
        Encoded::measure(Some(&img), meta.num_threads, || {
            encode_fast_lossless_dynamic(&img, &meta)
        })
        .with_context(|| format!("Fast-lossless encode failed: {}", input_display(args)))
    } else {
        let mode = match (coding.lossless, args.modular()) {
            (true, _) => "Modular",
            (false, ModularArg::Modular) => "Modular",
            _ => "VarDCT",
        };
        if routine {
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
            writeln!(
                std::io::stderr(),
                "WARNING: splines, dots and lossy modular arms take effect at effort 9 or 10."
            )?;
        }
        let config = encode_config(args, coding)?;
        Encoded::measure(Some(&img), config.num_threads, || {
            encode_image_dynamic(&img, &config)
        })
        .with_context(|| format!("EncodeImageJXL() failed: {}", input_display(args)))
    }
}

fn jpeg_config(args: &Args) -> JpegTranscodeConfig {
    JpegTranscodeConfig::default()
        .with_speed(args.speed())
        .with_jpeg_reconstruction(args.allow_jpeg_reconstruction == 1)
        .with_num_threads(args.thread_count())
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
        .with_color_encoding(args.color_space().to_color_encoding());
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
    if let Some(exif) = read_sidecar(args.exif.as_deref(), "EXIF")? {
        config = config.with_exif(exif);
    }
    if let Some(xmp) = read_sidecar(args.xmp.as_deref(), "XMP")? {
        config = config.with_xmp(xmp);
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
    drop(gm_bytes);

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
        .map(std::fs::read)
        .transpose()
        .with_context(|| {
            args.gain_map_alternate_icc_profile
                .as_ref()
                .map(|p| format!("Failed to read alternate ICC profile: {}", p.display()))
                .unwrap_or_default()
        })?;

    let mut gm = gain_map_from_image(gm_img, iso)?;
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

fn gain_map_from_image(img: DynamicImage, iso: IsoGainMap) -> Result<GainMap> {
    let (width, height) = (img.width() as usize, img.height() as usize);
    if matches!(img, DynamicImage::ImageRgba32F(_)) {
        bail!("unsupported gain map pixel format: {:?}", img.color());
    }
    // Map alpha is always discarded, independently of the primary image.
    Ok(match remove_alpha(img) {
        DynamicImage::ImageRgb8(buf) => GainMap::rgb8(buf.into_raw(), width, height, iso),
        DynamicImage::ImageLuma8(buf) => GainMap::gray8(buf.into_raw(), width, height, iso),
        DynamicImage::ImageRgb16(buf) => GainMap::rgb16(buf.into_raw(), 16, width, height, iso),
        DynamicImage::ImageLuma16(buf) => GainMap::gray16(buf.into_raw(), 16, width, height, iso),
        other => bail!("unsupported gain map pixel format: {:?}", other.color()),
    })
}

/// Standard encoder path (VarDCT lossy / modular lossless) for all pixel formats.
fn encode_image_dynamic(img: &DynamicImage, config: &EncodeConfig) -> Result<Vec<u8>> {
    let width = img.width() as usize;
    let height = img.height() as usize;

    let bytes = match img {
        DynamicImage::ImageLuma8(buf) => {
            jixel::encode_image_gray(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageLumaA8(buf) => {
            jixel::encode_image_gray_alpha(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageRgb8(buf) => jixel::encode_image(buf.as_raw(), width, height, config)?,
        DynamicImage::ImageRgba8(buf) => {
            jixel::encode_image_with_alpha(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageLuma16(buf) => {
            jixel::encode_image_gray_16bit(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageLumaA16(buf) => {
            jixel::encode_image_gray_alpha_16bit(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageRgb16(buf) => {
            jixel::encode_image_16bit(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageRgba16(buf) => {
            jixel::encode_image_with_alpha_16bit(buf.as_raw(), width, height, config)?
        }
        // jixel encodes f32 losslessly (finite, non-negative samples only) via
        // encode_f32_lossless_rgba; the guard lives in the library.
        DynamicImage::ImageRgb32F(buf) => {
            jixel::encode_image_f32(buf.as_raw(), width, height, config)?
        }
        DynamicImage::ImageRgba32F(buf) => {
            jixel::encode_image_with_alpha_f32(buf.as_raw(), width, height, config)?
        }
        // DynamicImage is #[non_exhaustive]; refuse to silently re-quantize
        // any pixel format the encoder cannot handle natively.
        other => bail!("unsupported pixel format: {:?}", other.color()),
    };
    Ok(bytes)
}

/// Fast-lossless path. Only integer formats are supported by this encoder.
fn encode_fast_lossless_dynamic(img: &DynamicImage, meta: &FlMeta) -> Result<Vec<u8>> {
    let width = img.width() as usize;
    let height = img.height() as usize;

    let color = if img.color().has_color() {
        jixel::ColorSpace::Rgb
    } else {
        jixel::ColorSpace::Gray
    };
    let alpha = img.has_alpha();
    let encode8 =
        |data: &[u8]| jixel::encode_fast_lossless(data, width, height, color, alpha, meta);
    let encode16 =
        |data: &[u16]| jixel::encode_fast_lossless_u16(data, width, height, color, alpha, 16, meta);
    use DynamicImage::*;
    Ok(match img {
        ImageLuma8(buf) => encode8(buf.as_raw())?,
        ImageLumaA8(buf) => encode8(buf.as_raw())?,
        ImageRgb8(buf) => encode8(buf.as_raw())?,
        ImageRgba8(buf) => encode8(buf.as_raw())?,
        ImageLuma16(buf) => encode16(buf.as_raw())?,
        ImageLumaA16(buf) => encode16(buf.as_raw())?,
        ImageRgb16(buf) => encode16(buf.as_raw())?,
        ImageRgba16(buf) => encode16(buf.as_raw())?,
        ImageRgb32F(_) | ImageRgba32F(_) => {
            bail!("--fast-lossless does not support float images. Use --lossless (-d 0).");
        }
        other => bail!(
            "--fast-lossless: unsupported pixel format: {:?}",
            other.color()
        ),
    })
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

fn prepare_pixels(img: DynamicImage, mode: i8, lossless: bool) -> DynamicImage {
    let strip = match mode {
        1 => true,
        2 => alpha_is_opaque(&img),
        -1 => !lossless && alpha_is_opaque(&img),
        _ => false,
    };
    if strip { remove_alpha(img) } else { img }
}

fn remove_alpha(img: DynamicImage) -> DynamicImage {
    use DynamicImage::*;
    let (w, h) = (img.width(), img.height());
    match img {
        ImageRgba8(b) => ImageRgb8(drop_alpha(w, h, b.into_raw())),
        ImageRgba16(b) => ImageRgb16(drop_alpha(w, h, b.into_raw())),
        ImageRgba32F(b) => ImageRgb32F(drop_alpha(w, h, b.into_raw())),
        ImageLumaA8(b) => ImageLuma8(drop_alpha(w, h, b.into_raw())),
        ImageLumaA16(b) => ImageLuma16(drop_alpha(w, h, b.into_raw())),
        other => other,
    }
}

/// Each copy leaves the next pixel intact. Keep the allocation after truncation.
fn drop_alpha<P: image::Pixel>(
    w: u32,
    h: u32,
    mut data: Vec<P::Subpixel>,
) -> image::ImageBuffer<P, Vec<P::Subpixel>> {
    let channels = P::CHANNEL_COUNT as usize;
    let pixels = w as usize * h as usize;
    for i in 1..pixels {
        let src = i * (channels + 1);
        data.copy_within(src..src + channels, i * channels);
    }
    data.truncate(pixels * channels);
    image::ImageBuffer::from_raw(w, h, data).expect("compaction preserves pixel count")
}

/// cjxl-style summary line. `pixels == 0` skips the bpp/speed stats (transcode);
/// Omit the fast-lossless worker count since small images can use fewer workers.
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

fn read_sidecar(path: Option<&Path>, name: &str) -> Result<Option<Vec<u8>>> {
    path.map(|p| {
        std::fs::read(p).with_context(|| format!("Failed to read {name} file: {}", p.display()))
    })
    .transpose()
}

fn fl_meta(args: &Args) -> Result<FlMeta> {
    let mut meta = args
        .color_space()
        .to_fl_meta()
        .with_num_threads(args.thread_count());
    if let Some(path) = &args.icc_profile {
        meta.icc = Some(
            std::fs::read(path)
                .with_context(|| format!("Failed to read ICC profile: {}", path.display()))?,
        );
    }
    if let Some(v) = args.orientation {
        meta.orientation = Orientation::from_exif(v).context("Invalid orientation value")?;
    }
    meta.exif = read_sidecar(args.exif.as_deref(), "EXIF")?;
    meta.xmp = read_sidecar(args.xmp.as_deref(), "XMP")?;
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
    fn signed_values_accept_both_syntaxes_with_the_same_bounds() {
        for (flag, good, bad) in [
            ("--num_threads", &["-1", "0", "4"][..], &["-2", "1.5"][..]),
            ("--strip_alpha", &["-1", "0", "2"], &["-2", "3"]),
            (
                "--gain_map_min",
                &["-1", "-1.5", "-64", "0"],
                &["-65", "0.1", "NaN", "-inf"],
            ),
        ] {
            for value in good.iter().chain(bad) {
                let joined = format!("{flag}={value}");
                for form in [&[flag, *value][..], &[&joined]] {
                    let parsed = Args::try_parse_from(
                        ["jixel-cli", "in.png"]
                            .into_iter()
                            .chain(form.iter().copied()),
                    );
                    assert_eq!(parsed.is_ok(), good.contains(value), "{form:?}");
                }
            }
            assert!(Args::try_parse_from(["jixel-cli", "in.png", flag, "--quiet"]).is_err());
        }
    }

    #[test]
    fn jpeg_effort_selects_entropy_search_speed() {
        use jixel::Speed;
        let default = jpeg_config(&parse(&["jixel-cli", "in.jpg"]));
        assert_eq!(default.speed, Speed::Fast);
        assert!(default.jpeg_reconstruction);
        for (effort, speed) in [
            ("1", Speed::UltraFast),
            ("7", Speed::Fast),
            ("9", Speed::Slow),
            ("10", Speed::ExtraSlow),
        ] {
            let args = parse(&[
                "jixel-cli",
                "in.jpg",
                "-e",
                effort,
                "--num_threads",
                "4",
                "--allow_jpeg_reconstruction",
                "0",
            ]);
            let config = jpeg_config(&args);
            assert_eq!(config.speed, speed);
            assert_eq!(config.num_threads, 4);
            assert!(!config.jpeg_reconstruction);
        }
    }

    #[test]
    fn fast_lossless_thread_limits_apply_to_every_color_preset() {
        let available = std::thread::available_parallelism().map_or(1, |n| n.get());
        for preset in [
            "srgb",
            "srgb-linear",
            "display-p3",
            "bt2020-pq",
            "bt2020-hlg",
        ] {
            for (value, expected) in [
                (None, available),
                (Some("-1"), available),
                (Some("0"), 1),
                (Some("1"), 1),
                (Some("4"), 4),
            ] {
                let mut argv = vec![
                    "jixel-cli",
                    "rgb.png",
                    "--fast-lossless",
                    "--color-space",
                    preset,
                ];
                if let Some(value) = value {
                    argv.extend(["--num_threads", value]);
                }
                let args = parse(&argv);
                assert_eq!(fl_meta(&args).unwrap().num_threads, expected);
                assert!(resolve_coding(&args, b"").is_ok());
            }
        }
    }

    #[test]
    fn output_defaults_to_input_jxl() {
        let args = parse(&["jixel-cli", "photo.png"]);
        assert!(
            matches!(resolve_output(&args), Ok(OutputTarget::File(p)) if p == Path::new("photo.jxl"))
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
            matches!(resolve_output(&args), Ok(OutputTarget::File(p)) if p == Path::new("out.jxl"))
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
        write_output(&OutputTarget::File(path.clone()), b"fake-jxl-bytes", false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"fake-jxl-bytes");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn write_output_to_missing_directory_errors() {
        let target = OutputTarget::File(PathBuf::from("/nonexistent-dir-xyz/out.jxl"));
        assert!(write_output(&target, b"x", false).is_err());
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

    #[test]
    fn prepare_pixels_reuses_storage_without_changing_sample_depth() {
        use DynamicImage::*;
        use image::{ImageBuffer, LumaA, Rgba};
        for w in [1, 5] {
            for opaque in [true, false] {
                let base = ImageRgba16(ImageBuffer::from_fn(w, 1, |x, _| {
                    Rgba([
                        1 + x as u16 * 7919,
                        127,
                        65534,
                        if opaque || x + 1 < w { 65535 } else { 12345 },
                    ])
                }));
                let gray = ImageLumaA16(ImageBuffer::from_fn(w, 1, |x, _| {
                    LumaA([x as u16 * 15971, if opaque { 65535 } else { 54321 }])
                }));
                let mut float = base.to_rgba32f();
                if opaque {
                    float.get_pixel_mut(0, 0)[3] = 1.25;
                }
                for image in [
                    ImageRgba8(base.to_rgba8()),
                    ImageRgba32F(float),
                    base,
                    ImageLumaA8(gray.to_luma_alpha8()),
                    gray,
                ] {
                    let expected = match &image {
                        ImageRgba8(_) => ImageRgb8(image.to_rgb8()),
                        ImageRgba16(_) => ImageRgb16(image.to_rgb16()),
                        ImageRgba32F(_) => ImageRgb32F(image.to_rgb32f()),
                        ImageLumaA8(_) => ImageLuma8(image.to_luma8()),
                        ImageLumaA16(_) => ImageLuma16(image.to_luma16()),
                        _ => unreachable!(),
                    };
                    for (mode, lossless, strip) in [
                        (0, false, false),
                        (1, true, true),
                        (2, true, opaque),
                        (-1, true, false),
                        (-1, false, opaque),
                    ] {
                        let owned = image.clone();
                        let storage = owned.as_bytes().as_ptr();
                        let result = prepare_pixels(owned, mode, lossless);
                        assert_eq!(&result, if strip { &expected } else { &image });
                        assert_eq!(result.as_bytes().as_ptr(), storage);
                    }
                }
            }
        }
    }

    #[test]
    fn rgb_gain_map_takes_ownership_of_decoded_samples() {
        let img = image::open("test-images/rgb.png").unwrap();
        let storage = img.as_bytes().as_ptr();
        let metadata = IsoGainMap::from_floats(&GainMapFloats::default()).unwrap();
        let map = gain_map_from_image(img, metadata).unwrap();
        let jixel::GainMapPixels::Rgb8(samples) = map.pixels else {
            panic!("expected RGB8")
        };
        assert_eq!(samples.as_ptr(), storage);
    }

    #[test]
    fn no_clobber_keeps_a_competing_writer_and_removes_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.jxl");
        let target = OutputTarget::File(path.clone());
        check_output(Path::new("-"), &target, true).unwrap();
        std::fs::write(&path, b"winner").unwrap();
        let err = write_output(&target, b"late", true).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
        assert_eq!(std::fs::read(path).unwrap(), b"winner");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn separator_aliases_are_unambiguous_and_keep_signed_bounds() {
        use clap::CommandFactory;
        Args::command().debug_assert();
        for (canonical, alias, value) in [
            ("--num_threads", "--num-threads", "-1"),
            ("--strip_alpha", "--strip-alpha", "-1"),
            ("--gain_map_min", "--gain-map-min", "-1.5"),
        ] {
            for name in [canonical, alias] {
                let joined = format!("{name}={value}");
                for form in [&[joined.as_str()][..], &[name, value]] {
                    let args = Args::try_parse_from(
                        ["jixel-cli", "in.png"]
                            .into_iter()
                            .chain(form.iter().copied()),
                    )
                    .unwrap();
                    match canonical {
                        "--num_threads" => assert_eq!(args.num_threads, Some(-1)),
                        "--strip_alpha" => assert_eq!(args.strip_alpha, -1),
                        _ => assert_eq!(args.gain_map_min, Some(-1.5)),
                    }
                }
                assert!(Args::try_parse_from(["jixel-cli", "in.png", name, "-70"]).is_err());
            }
            let error =
                Args::try_parse_from(["jixel-cli", "in.png", canonical, value, alias, value])
                    .unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
        }
        for arg in Args::command().get_arguments() {
            if let Some(name) = arg.get_long().filter(|s| s.contains(['-', '_'])) {
                let alias = if name.contains('-') {
                    name.replace('-', "_")
                } else {
                    name.replace('_', "-")
                };
                assert!(
                    arg.get_all_aliases()
                        .unwrap_or_default()
                        .contains(&alias.as_str()),
                    "{name}"
                );
            }
        }
    }
}
