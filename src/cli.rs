//! CLI arguments for jixel-cli, aligned with libjxl's `cjxl`.
//!
//! Long/short flag spellings and value semantics follow `cjxl` (main branch)
//! wherever jixel's API can express them. jixel-only extensions are marked.

use std::path::PathBuf;

use clap::{ArgAction, Parser, ValueEnum};
use jixel::{
    Arbiter, CodingTransform, ColorEncoding, DecodingSpeed, FlMeta, GroupOrder, LossyModular, Speed,
};

/// Parse a bounded float flag value with a cjxl-style message.
fn bounded_f32(min: f32, max: f32) -> impl Fn(&str) -> Result<f32, String> + Clone {
    move |s: &str| {
        let v: f32 = s.parse().map_err(|e| format!("invalid float: {e}"))?;
        if v.is_finite() && (min..=max).contains(&v) {
            Ok(v)
        } else {
            Err(format!("{v} is not in {min}..={max}"))
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "jixel-cli",
    version,
    about = "JPEG XL encoder (cjxl-compatible CLI on top of jixel)",
    after_help = "Multiword options accept either hyphens or underscores."
)]
pub struct Args {
    /// the input image (PNG, JPEG, GIF, JXL, WebP, EXR, ...).
    ///
    /// Use `-` to read the image from stdin (e.g. in a pipe).
    pub input: PathBuf,

    /// the compressed JXL output (a regular file, default: INPUT with .jxl).
    /// Choose a different output for JXL input, e.g. photo-new.jxl.
    ///
    /// Existing unrelated outputs are replaced unless --no-clobber is set.
    /// Use `-` to write the JXL bytes to stdout (e.g. in a pipe).
    /// When INPUT is `-`, OUTPUT is required: no file name can be
    /// derived from stdin, so bare `jixel-cli -` is an error.
    #[arg(value_name = "OUTPUT")]
    pub output: Option<PathBuf>,

    /// Visual distance, 0 to 25 (0 lossless).
    ///
    /// Measured in JND units.
    ///   0.0 = lossless (default for JPEG/GIF input).
    ///   1.0 = visually lossless (default otherwise).
    #[arg(help_heading = "Quality")]
    #[arg(
        short,
        long,
        value_name = "DISTANCE",
        value_parser = bounded_f32(0.0, 25.0)
    )]
    pub distance: Option<f32>,

    /// Quality, 0 to 100 (100 lossless).
    ///
    /// Converts to visual distance. Cannot be combined with --distance.
    #[arg(help_heading = "Quality")]
    #[arg(
        short,
        long,
        value_name = "QUALITY",
        value_parser = bounded_f32(0.0, 100.0)
    )]
    pub quality: Option<f32>,

    /// Encoder effort, 1 to 10 (default 7).
    ///
    /// Higher effort searches more encodings at the
    /// same distance. Usually smaller output at equal quality, but the search
    /// targets the perceptual metric, so the top tier can land a few bytes
    /// above `-e 9`. Mapped onto jixel's six speed/density tiers:
    /// 1 UltraFast, 2-3 Fastest, 4-7 Fast (default), 8 Medium, 9 Slow,
    /// 10 ExtraSlow.
    /// For JPEG transcoding this controls entropy search. Rejected with --fast-lossless.
    #[arg(help_heading = "Quality")]
    #[arg(
        short,
        long,
        value_name = "EFFORT",
        value_parser = clap::value_parser!(u32).range(1..=10)
    )]
    pub effort: Option<u32>,

    /// Lossy mode (0 VarDCT, 1 Modular, 2 auto).
    ///
    /// 0 = use VarDCT mode, 1 = use Modular mode, 2 = heuristic "auto"
    /// (jixel both-arms extension). Lossy only; default VarDCT.
    /// Rejected with --fast-lossless.
    #[arg(help_heading = "Quality")]
    #[arg(short, long, value_name = "MODULAR", value_enum)]
    pub modular: Option<ModularArg>,

    /// Lossless encoding, alias for --distance=0 (pixel path).
    #[arg(help_heading = "Quality")]
    #[arg(long)]
    pub lossless: bool,

    /// Fast lossless encoding of 8/16-bit integers.
    ///
    /// Supports
    /// --num_threads, --strip_alpha, --color-space, --icc-profile,
    /// --orientation, --exif and --xmp. No effort, distance or gain map control.
    #[arg(help_heading = "Quality", alias = "fast_lossless")]
    #[arg(long)]
    pub fast_lossless: bool,

    /// Transcode JPEG (1, default) or encode pixels (0).
    ///
    /// 1 = lossless JPEG transcode (default for JPEG). 0 = encode decoded
    /// pixels without original JPEG reconstruction. Use -j 0 for metadata
    /// overrides (lossless pixels by default) or -j 0 -d 1 for lossy pixels.
    #[arg(help_heading = "JPEG", alias = "lossless-jpeg")]
    #[arg(
        short = 'j',
        long = "lossless_jpeg",
        value_name = "0|1",
        value_parser = clap::value_parser!(u32).range(0..=1)
    )]
    pub lossless_jpeg: Option<u32>,

    /// Store JPEG reconstruction data.
    ///
    /// Disable/enable storing JPEG reconstruction metadata with lossless JPEG
    /// transcoding (default 1).
    #[arg(help_heading = "JPEG", alias = "allow-jpeg-reconstruction")]
    #[arg(
        long = "allow_jpeg_reconstruction",
        value_name = "0|1",
        default_value_t = 1,
        value_parser = clap::value_parser!(u32).range(0..=1)
    )]
    pub allow_jpeg_reconstruction: u32,

    /// Worker limit (-1 machine default, 0 single-threaded).
    ///
    /// Fast lossless can use fewer workers for small images.
    #[arg(help_heading = "Performance", alias = "num-threads")]
    #[arg(
        long = "num_threads",
        allow_negative_numbers = true,
        value_name = "THREADS",
        value_parser = clap::value_parser!(i64).range(-1..)
    )]
    pub num_threads: Option<i64>,

    /// Trade lossless density for decoding speed.
    ///
    /// Higher values improve decode speed at the expense of quality or
    /// density, 0 .. 4 (default 0). Lossless only.
    /// Rejected with --fast-lossless.
    #[arg(help_heading = "Performance", alias = "faster-decoding")]
    #[arg(
        long = "faster_decoding",
        value_name = "0..4",
        default_value_t = 0,
        value_parser = clap::value_parser!(u32).range(0..=4)
    )]
    pub faster_decoding: u32,

    /// More progressive/responsive decoding.
    #[arg(help_heading = "Progressive encoding")]
    #[arg(short, long)]
    pub progressive: bool,

    /// Enable lossy progressive DC previews.
    ///
    /// Progressive DC for lossy VarDCT: code the image's 1:8 DC plane as its
    /// own squeezed modular frame ahead of the main frame, letting a decoder
    /// show previews refining from 1:256 down to 1:8 before AC data arrives.
    /// Costs some size; applies to XYB frames without alpha only. Defaults to
    /// off. Lossy-only: rejected with --lossless / -d 0 / -q 100,
    /// --fast-lossless and JPEG transcoding.
    #[arg(help_heading = "Progressive encoding", alias = "progressive-dc")]
    #[arg(
        long = "progressive_dc",
        value_name = "0|1",
        value_parser = clap::value_parser!(u32).range(0..=1)
    )]
    pub progressive_dc: Option<u32>,

    /// Limit progressive DC preview levels.
    ///
    /// Number of squeeze levels kept in the progressive DC frame (finest
    /// first; each level halves the preview resolution). Unset squeezes down
    /// to an 8x8 preview; values clamp to what the DC image allows. Requires
    /// --progressive_dc=1. Lossy-only.
    #[arg(help_heading = "Progressive encoding", alias = "progressive-dc-levels")]
    #[arg(
        long = "progressive_dc_levels",
        value_name = "LEVELS",
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub progressive_dc_levels: Option<u32>,

    /// Group order for lossy progressive rendering.
    ///
    /// Order in which a lossy VarDCT frame stores its groups, for progressive
    /// rendering (default scanline). Lossy-only: rejected with --lossless /
    /// -d 0 / -q 100, --fast-lossless and JPEG transcoding.
    #[arg(help_heading = "Progressive encoding", alias = "group-order")]
    #[arg(long = "group_order", value_enum, default_value = "scanline")]
    pub group_order: GroupOrderArg,

    /// Strip alpha (-1 auto, 0 never, 1 always, 2 if opaque).
    ///
    /// Alpha stripping mode:
    ///   -1 = encoder chooses (strip if empty for lossy, keep for lossless)
    ///    0 = never strip.  1 = always strip.  2 = strip if fully opaque.
    #[arg(help_heading = "Color and metadata", alias = "strip-alpha")]
    #[arg(
        long = "strip_alpha",
        allow_negative_numbers = true,
        value_name = "-1|0|1|2",
        default_value_t = -1,
        value_parser = clap::value_parser!(i8).range(-1..=2)
    )]
    pub strip_alpha: i8,

    /// Peak intensity in nits (0 auto).
    ///
    /// Upper bound on the intensity level present in the image, in nits.
    /// 0 = choose a sensible value based on the color encoding (default).
    #[arg(help_heading = "Color and metadata", alias = "intensity-target")]
    #[arg(
        long = "intensity_target",
        value_name = "NITS",
        default_value_t = 0.0,
        value_parser = bounded_f32(0.0, f32::INFINITY)
    )]
    pub intensity_target: f32,

    /// Pixel color encoding (default: srgb). JPEG input requires -j 0.
    #[arg(help_heading = "Color and metadata", alias = "color_space")]
    #[arg(long, value_enum)]
    pub color_space: Option<ColorSpaceArg>,

    /// Embed an ICC profile from file. JPEG input requires -j 0.
    #[arg(help_heading = "Color and metadata", alias = "icc_profile")]
    #[arg(long, value_name = "ICC_FILE")]
    pub icc_profile: Option<PathBuf>,

    /// EXIF orientation value (1-8) to signal for display. JPEG input requires -j 0.
    #[arg(help_heading = "Color and metadata")]
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=8))]
    pub orientation: Option<u8>,

    /// Embed raw TIFF bytes without an EXIF offset or box header.
    #[arg(help_heading = "Color and metadata")]
    #[arg(long, value_name = "EXIF_FILE")]
    pub exif: Option<PathBuf>,

    /// Embed the original XMP packet without a box header.
    #[arg(help_heading = "Color and metadata")]
    #[arg(long, value_name = "XMP_FILE")]
    pub xmp: Option<PathBuf>,

    /// Attach an HDR gain map.
    ///
    /// Supply the map image. Requires -j 0 for JPEG and excludes --fast-lossless.
    #[arg(help_heading = "HDR gain maps", alias = "gain_map")]
    #[arg(long, value_name = "FILE")]
    pub gain_map: Option<PathBuf>,

    /// Alternate HDR color space.
    ///
    /// Requires --gain-map. Defaults to the primary --color-space.
    #[arg(
        help_heading = "HDR gain maps",
        alias = "gain_map_alternate_color_space"
    )]
    #[arg(long, value_enum, value_name = "COLOR")]
    pub gain_map_alternate_color_space: Option<ColorSpaceArg>,

    /// Alternate HDR ICC profile.
    ///
    /// Requires --gain-map.
    #[arg(
        help_heading = "HDR gain maps",
        alias = "gain-map-alternate-icc-profile"
    )]
    #[arg(long = "gain_map_alternate_icc_profile", value_name = "ICC_FILE")]
    pub gain_map_alternate_icc_profile: Option<PathBuf>,

    /// Minimum log2 gain in the gain map (default 0.0).
    /// Requires --gain-map.
    #[arg(help_heading = "HDR gain maps", alias = "gain-map-min")]
    #[arg(long = "gain_map_min", allow_negative_numbers = true, value_name = "GAIN", value_parser = bounded_f32(-64.0, 0.0))]
    pub gain_map_min: Option<f32>,

    /// Maximum log2 gain in the gain map (default 2.0).
    /// Requires --gain-map.
    #[arg(help_heading = "HDR gain maps", alias = "gain-map-max")]
    #[arg(long = "gain_map_max", value_name = "GAIN", value_parser = bounded_f32(0.0, 64.0))]
    pub gain_map_max: Option<f32>,

    /// HDR headroom of the base (SDR) image in stops (log2), default 0.0.
    /// Requires --gain-map.
    #[arg(help_heading = "HDR gain maps", alias = "base-hdr-headroom")]
    #[arg(long = "base_hdr_headroom", value_name = "STOPS")]
    pub base_hdr_headroom: Option<f32>,

    /// HDR headroom of the alternate (HDR) image in stops (log2), default 2.0.
    /// Requires --gain-map.
    #[arg(help_heading = "HDR gain maps", alias = "alternate-hdr-headroom")]
    #[arg(long = "alternate_hdr_headroom", value_name = "STOPS")]
    pub alternate_hdr_headroom: Option<f32>,

    /// Encode the gain map losslessly.
    ///
    /// By default the encoder uses lossy compression for the map.
    /// Requires --gain-map.
    #[arg(help_heading = "HDR gain maps", alias = "gain_map_lossless")]
    #[arg(long)]
    pub gain_map_lossless: bool,

    /// Enable patches (auto by default).
    ///
    /// 0 = disable patches, 1 = enable. Default = encoder chooses
    /// (enabled, but disabled automatically with --progressive).
    #[arg(help_heading = "Advanced settings")]
    #[arg(long, value_name = "0|1", value_parser = clap::value_parser!(u32).range(0..=1))]
    pub patches: Option<u32>,

    /// Enable dots at effort 9 or 10.
    ///
    /// 0 = disable dots, 1 = enable. Default = encoder chooses
    /// (jixel's default is disabled). Dots take effect at effort 9-10
    /// (jixel `Speed::Slow`) and at the default decoding speed only.
    #[arg(help_heading = "Advanced settings")]
    #[arg(long, value_name = "0|1", value_parser = clap::value_parser!(u32).range(0..=1))]
    pub dots: Option<u32>,

    /// Enable experimental spline detection (jixel; needs effort >= 9).
    #[arg(help_heading = "Advanced settings")]
    #[arg(long)]
    pub splines: bool,

    /// Enable learned rate pricing.
    ///
    /// Learned rate pricing (jixel-only; default on).
    /// 0 = disable, 1 = enable. Chooses VarDCT transforms by what each
    /// candidate costs under the image's own coefficient statistics instead of
    /// a fixed rate model. Takes effect at effort 9-10 (jixel `Speed::Slow`).
    #[arg(help_heading = "Advanced settings", alias = "learned_rate")]
    #[arg(long, value_name = "0|1", default_value_t = 1, value_parser = clap::value_parser!(u32).range(0..=1))]
    pub learned_rate: u32,

    /// Perceptual metric for lossy encoding.
    ///
    /// Perceptual metric the lossy encoder tunes its rate-distortion decisions
    /// for (jixel-only, new in jixel 0.4.1; default `ssimulacra2`).
    /// `ssimulacra2` = SSIMULACRA 2; `cvvdp` = ColorVideoVDP (via cvvdp-lite),
    /// better for HDR and color-accuracy-critical content. Like `--learned-rate`
    /// it only takes effect at effort 9-10 (jixel `Speed::Slow`), and CVVDP
    /// additionally requires the XYB coding transform (the default; see
    /// --coding-transform). Lossy-only: rejected with --lossless,
    /// --fast-lossless and JPEG transcoding.
    #[arg(help_heading = "Advanced settings")]
    #[arg(long, value_enum, default_value = "ssimulacra2")]
    pub arbiter: ArbiterArg,

    /// Lossy color transform.
    ///
    /// Color transform that lossy frames are coded in (jixel-only; default `xyb`).
    /// `xyb` = perceptual XYB (default); `ycbcr` = JPEG-matrix Cb/Y/Cr;
    /// `rgb` = samples unchanged, coded as R/G/B. Lossy-only: rejected with
    /// --lossless, --fast-lossless and JPEG transcoding.
    #[arg(help_heading = "Advanced settings", alias = "coding_transform")]
    #[arg(long, value_enum, default_value = "xyb")]
    pub coding_transform: CodingTransformArg,

    /// Allow automatic containers (0 only).
    ///
    /// 0 = do not use the container format unless it is needed (jixel's only
    /// mode). 1 is rejected: jixel cannot force a container.
    #[arg(help_heading = "Output and reporting")]
    #[arg(long, value_name = "0|1", value_parser = clap::value_parser!(u32).range(0..=1))]
    pub container: Option<u32>,

    /// Refuse to overwrite an existing output file. Requires file output.
    #[arg(help_heading = "Output and reporting", alias = "no_clobber")]
    #[arg(long)]
    pub no_clobber: bool,

    /// Print detailed size, speed and timing statistics to stderr.
    ///
    /// Safe with binary stdout and -v. Conflicts with --quiet and --json.
    #[arg(help_heading = "Output and reporting")]
    #[arg(long, conflicts_with_all = ["quiet", "json"])]
    pub stats: bool,

    /// Write a JSON report to stdout after saving the output file.
    ///
    /// Requires file output. Conflicts with --quiet, -v and --stats.
    #[arg(help_heading = "Output and reporting")]
    #[arg(long, conflicts_with_all = ["quiet", "verbose"])]
    pub json: bool,

    /// Minimal printing.
    #[arg(help_heading = "Output and reporting")]
    #[arg(long)]
    pub quiet: bool,

    /// Verbose printing; can be repeated.
    #[arg(help_heading = "Output and reporting")]
    #[arg(short, long, action = ArgAction::Count)]
    pub verbose: u8,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ModularArg {
    /// VarDCT mode (cjxl `-m 0`).
    #[value(alias = "0")]
    Vardct,
    /// Modular mode (cjxl `-m 1`).
    #[value(alias = "1")]
    Modular,
    /// Heuristic: encode both arms, keep the smaller (jixel `Auto`).
    #[value(alias = "2", alias = "auto")]
    Auto,
}

impl From<ModularArg> for LossyModular {
    fn from(v: ModularArg) -> Self {
        match v {
            ModularArg::Vardct => LossyModular::Off,
            ModularArg::Modular => LossyModular::Force,
            ModularArg::Auto => LossyModular::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ArbiterArg {
    /// SSIMULACRA 2 (default).
    Ssimulacra2,
    /// ColorVideoVDP (better for HDR and color-accuracy-critical content).
    Cvvdp,
}

impl From<ArbiterArg> for Arbiter {
    fn from(v: ArbiterArg) -> Self {
        match v {
            ArbiterArg::Ssimulacra2 => Arbiter::Ssimulacra2,
            ArbiterArg::Cvvdp => Arbiter::Cvvdp,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CodingTransformArg {
    /// Perceptual XYB (default).
    Xyb,
    /// JPEG-matrix Cb/Y/Cr.
    Ycbcr,
    /// Samples unchanged: R/G/B.
    Rgb,
}

impl From<CodingTransformArg> for CodingTransform {
    fn from(v: CodingTransformArg) -> Self {
        match v {
            CodingTransformArg::Xyb => CodingTransform::Xyb,
            CodingTransformArg::Ycbcr => CodingTransform::YCbCr,
            CodingTransformArg::Rgb => CodingTransform::Rgb,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GroupOrderArg {
    /// Row by row from the top left (default; cjxl `--group_order=0`).
    #[value(name = "scanline", alias = "0")]
    Scanline,
    /// Rings around the image center, swept clockwise from the top (cjxl
    /// `--group_order=1`).
    #[value(name = "center-first", alias = "center_first", alias = "1")]
    CenterFirst,
    /// Corner-to-corner diagonals first, then bands farther out (jixel-only
    /// extension; no cjxl equivalent).
    #[value(name = "diagonals", alias = "2")]
    Diagonals,
}

impl From<GroupOrderArg> for GroupOrder {
    fn from(v: GroupOrderArg) -> Self {
        match v {
            GroupOrderArg::Scanline => GroupOrder::Scanline,
            GroupOrderArg::CenterFirst => GroupOrder::CenterFirst,
            GroupOrderArg::Diagonals => GroupOrder::Diagonals,
        }
    }
}

impl Args {
    pub fn color_space(&self) -> ColorSpaceArg {
        self.color_space.unwrap_or(ColorSpaceArg::Srgb)
    }

    /// cjxl's `--effort` default is 7 (jixel `Speed::Fast`).
    pub fn effort(&self) -> u32 {
        self.effort.unwrap_or(7)
    }

    /// cjxl's `-m` default is "encoder chooses"; jixel's lossy default is VarDCT.
    pub fn modular(&self) -> ModularArg {
        self.modular.unwrap_or(ModularArg::Vardct)
    }

    /// cjxl `--num_threads`: -1 = machine default, 0 = no multithreading.
    pub fn thread_count(&self) -> usize {
        match self.num_threads.unwrap_or(-1) {
            -1 => std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
            0 => 1,
            n => n as usize,
        }
    }

    /// Resolve the cjxl effort range onto jixel's six speed/density tiers.
    ///
    /// jixel orders its tiers `UltraFast < Fastest < Fast < Medium < Slow <
    /// ExtraSlow`; each slower tier is a strict superset of the tools of every
    /// faster one, so this mapping is monotonic: raising `--effort` never picks
    /// a faster (less thorough) tier.
    ///
    /// Effort 7 - cjxl's default - lands on jixel's own `#[default]`
    /// `Speed::Fast`, so the default invocation is unchanged. Efforts 9-10 stay
    /// on `Slow`/`ExtraSlow`, which is where jixel gates its `Slow`-only tools
    /// (`--splines`, `--dots`, `--learned-rate`, `--arbiter`).
    pub fn speed(&self) -> Speed {
        match self.effort() {
            1 => Speed::UltraFast,
            2..=3 => Speed::Fastest,
            4..=7 => Speed::Fast,
            8 => Speed::Medium,
            9 => Speed::Slow,
            _ => Speed::ExtraSlow,
        }
    }

    /// Resolve cjxl `--faster_decoding` 0..4 onto jixel's DecodingSpeed.
    pub fn decoding_speed(&self) -> DecodingSpeed {
        match self.faster_decoding {
            0 => DecodingSpeed::Slow,
            1..=2 => DecodingSpeed::Fast,
            _ => DecodingSpeed::Fastest,
        }
    }

    /// cjxl `--dots`: default = encoder chooses, which maps to jixel's off
    /// (`dots` defaults to false). Explicit `--dots=1` turns it on.
    pub fn dots_enabled(&self) -> bool {
        self.dots.map(|d| d == 1).unwrap_or(false)
    }

    /// jixel-only `--learned-rate`: default on (jixel's default is `true`).
    pub fn learned_rate_enabled(&self) -> bool {
        self.learned_rate == 1
    }

    /// jixel-only `--arbiter`: default SSIMULACRA 2. `false` means the user
    /// explicitly selected a different perceptual metric (CVVDP).
    pub fn arbiter_is_default(&self) -> bool {
        self.arbiter == ArbiterArg::Ssimulacra2
    }

    /// jixel-only `--coding-transform`: default XYB. `false` means the user
    /// explicitly selected YCbCr or Rgb.
    pub fn coding_transform_is_default(&self) -> bool {
        self.coding_transform == CodingTransformArg::Xyb
    }

    /// cjxl `--progressive_dc`: 1 = enable the progressive DC frame.
    pub fn progressive_dc_enabled(&self) -> bool {
        self.progressive_dc.map(|v| v == 1).unwrap_or(false)
    }

    /// jixel-only `--group_order`: default scanline. `false` means the user
    /// explicitly selected center-first or diagonals.
    pub fn group_order_is_default(&self) -> bool {
        self.group_order == GroupOrderArg::Scanline
    }

    /// Validate that gain-map-only options are not used without --gain-map.
    pub fn validate_gain_map(&self) -> Result<(), String> {
        if self.gain_map.is_none() {
            for (is_set, flag) in [
                (
                    self.gain_map_alternate_color_space.is_some(),
                    "--gain-map-alternate-color-space",
                ),
                (
                    self.gain_map_alternate_icc_profile.is_some(),
                    "--gain_map_alternate_icc_profile",
                ),
                (self.gain_map_max.is_some(), "--gain_map_max"),
                (self.gain_map_min.is_some(), "--gain_map_min"),
                (self.base_hdr_headroom.is_some(), "--base_hdr_headroom"),
                (
                    self.alternate_hdr_headroom.is_some(),
                    "--alternate_hdr_headroom",
                ),
                (self.gain_map_lossless, "--gain-map-lossless"),
            ] {
                if is_set {
                    return Err(format!("{flag} requires --gain-map to also be specified"));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ColorSpaceArg {
    /// sRGB primaries + sRGB transfer (default)
    Srgb,
    /// sRGB primaries, linear transfer
    SrgbLinear,
    /// Display P3 primaries + sRGB transfer
    DisplayP3,
    /// BT.2020 primaries + PQ transfer (Rec.2100 HDR10)
    Bt2020Pq,
    /// BT.2020 primaries + HLG transfer
    Bt2020Hlg,
}

impl ColorSpaceArg {
    pub fn to_color_encoding(self) -> ColorEncoding {
        match self {
            ColorSpaceArg::Srgb => ColorEncoding::srgb(),
            ColorSpaceArg::SrgbLinear => ColorEncoding::srgb_linear(),
            ColorSpaceArg::DisplayP3 => ColorEncoding::display_p3(),
            ColorSpaceArg::Bt2020Pq => ColorEncoding::bt2020_pq(),
            ColorSpaceArg::Bt2020Hlg => ColorEncoding::bt2020_hlg(),
        }
    }

    pub fn to_fl_meta(self) -> FlMeta {
        match self {
            ColorSpaceArg::Srgb => FlMeta::srgb(),
            ColorSpaceArg::SrgbLinear => FlMeta::linear(),
            ColorSpaceArg::DisplayP3 => FlMeta::display_p3(),
            ColorSpaceArg::Bt2020Pq => FlMeta::rec2100_pq(),
            ColorSpaceArg::Bt2020Hlg => FlMeta::rec2100_hlg(),
        }
    }
}
