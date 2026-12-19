//! Decodes jixel-cli outputs with jxl-oxide (pure-Rust JPEG XL decoder) and
//! verifies them against the original pixels.
//! Run: cargo run --release --example verify

use image::{DynamicImage, GenericImageView};
use jxl_oxide::integration::JxlDecoder;

#[derive(Clone, Copy, PartialEq)]
enum Expect {
    /// Lossless: decoded pixels must match the source bit-exactly in the
    /// source's native sample space (see `exact_mismatch`).
    Exact,
    /// Lossy/transcode: must decode; report PSNR and max error.
    Report,
    /// Must decode without error only (e.g. orientation swaps dimensions).
    DecodeOnly,
}

struct Case {
    src: &'static str,
    jxl: &'static str,
    expect: Expect,
}

const CASES: &[Case] = &[
    // ---- lossless: bit-exact roundtrip required ----
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossless-q100.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossless-d0.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/threads-0.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/threads-4.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/fd3-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/fast-lossless.jxl",
        expect: Expect::Exact,
    },
    // lossless must stay bit-exact at every newly reachable speed tier
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossless-e1.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossless-e8.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossless-e10.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgba.png",
        jxl: "test-output/rgba-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgba_opaque.png",
        jxl: "test-output/rgba-strip1.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/gray.png",
        jxl: "test-output/gray-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/gray16.png",
        jxl: "test-output/gray16-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/gray16.png",
        jxl: "test-output/gray16-fl.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/graya16.png",
        jxl: "test-output/graya16-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb16.png",
        jxl: "test-output/rgb16-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb16.png",
        jxl: "test-output/rgb16-fl.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgba16.png",
        jxl: "test-output/rgba16-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.jpg",
        jxl: "test-output/jpeg-pixels-lossless.jxl",
        expect: Expect::Exact,
    },
    // f32 lossless (jixel encode_f32_lossless_rgba): IEEE-754 bit-exact
    Case {
        src: "test-images/rgbf.exr",
        jxl: "test-output/rgbf-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgbaf.exr",
        jxl: "test-output/rgbaf-lossless.jxl",
        expect: Expect::Exact,
    },
    // ---- lossy: must decode with acceptable fidelity ----
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossy-default.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossy-d05.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossy-q85.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/lossy-e2.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/slow-e9.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/splines-e9.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/modular-lossy.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/modular-auto.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/progressive.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/no-patches.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/p3-color.jxl",
        expect: Expect::Report,
    },
    // jixel 0.4.1 lossy controls: --arbiter (perceptual metric) and
    // --coding-transform (XYB / YCbCr / Rgb) must all produce decodable streams.
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/arbiter-cvvdp.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/arbiter-ss2.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/cvvdp-xyb-e9.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/ct-ycbcr.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/ct-rgb.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/ct-xyb.jxl",
        expect: Expect::Report,
    },
    // jixel 0.4.2 lossy controls: --progressive_dc / --progressive_dc_levels
    // (progressive DC frame) and --group_order (center-first / diagonals) must
    // all produce decodable streams.
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/pdc-on.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/pdc-levels.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/go-center.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/go-diag.jxl",
        expect: Expect::Report,
    },
    // effort tier boundaries must all produce decodable lossy streams
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/effort-e1.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/effort-e8.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/effort-e10.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgba.png",
        jxl: "test-output/rgba-default.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgba_opaque.png",
        jxl: "test-output/rgbaop-lossy.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/gray.png",
        jxl: "test-output/gray-lossy.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/gray16.png",
        jxl: "test-output/gray16-lossy.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb16.png",
        jxl: "test-output/rgb16-lossy.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb16.png",
        jxl: "test-output/rgb16-e2.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgba16.png",
        jxl: "test-output/rgba16-lossy.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgbf.exr",
        jxl: "test-output/rgbf-exr.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgbaf.exr",
        jxl: "test-output/rgbaf-lossy.jxl",
        expect: Expect::Report,
    },
    // ---- JXL input (pixel decode via jxl-oxide) ----
    Case {
        src: "test-images/rgb.jxl",
        jxl: "test-output/jxl-input-lossless.jxl",
        expect: Expect::Exact,
    },
    Case {
        src: "test-images/rgb.jxl",
        jxl: "test-output/jxl-input-lossy.jxl",
        expect: Expect::Report,
    },
    // ---- JPEG paths ----
    Case {
        src: "test-images/rgb.jpg",
        jxl: "test-output/jpeg-implicit.jxl",
        expect: Expect::Report,
    },
    Case {
        src: "test-images/rgb.jpg",
        jxl: "test-output/jpeg-pixels.jxl",
        expect: Expect::Report,
    },
    // ---- orientation changes rendered size ----
    Case {
        src: "test-images/rgb.png",
        jxl: "test-output/orient-6.jxl",
        expect: Expect::DecodeOnly,
    },
];

fn main() {
    // Every case reads an encoder output produced by the test matrix
    // (run-tests.ps1) plus its source fixture. If none of the outputs exist,
    // the matrix was never run — report that instead of 41 identical
    // "path not found" failures.
    if !CASES.iter().any(|c| std::path::Path::new(c.jxl).exists()) {
        eprintln!(
            "ERROR: no .jxl files found under test-output/ — run the encode \
             matrix (run-tests.ps1) before verify."
        );
        std::process::exit(2);
    }

    let mut failures = 0usize;
    let mut missing_outputs = 0usize;
    let mut missing_sources = 0usize;
    for case in CASES {
        // Report *both* missing files up front: a fixture the matrix did not
        // create (e.g. gen-test-images.ps1 not run) is otherwise indistinguishable
        // from a genuinely unencoded output.
        let src_missing = !std::path::Path::new(case.src).exists();
        let jxl_missing = !std::path::Path::new(case.jxl).exists();
        if src_missing {
            missing_sources += 1;
        }
        if jxl_missing {
            missing_outputs += 1;
        }
        match run_case(case) {
            Ok(msg) => println!("OK   {:<28} {msg}", name(case.jxl)),
            Err(e) => {
                failures += 1;
                println!("FAIL {:<28} {e}", name(case.jxl));
            }
        }
    }
    println!();
    if failures == 0 {
        println!("All {} verification cases passed.", CASES.len());
    } else {
        if missing_sources > 0 {
            eprintln!(
                "note: {missing_sources} case(s) missing source fixtures — run \
                 gen-test-images.ps1 / gen16 before verify."
            );
        }
        if missing_outputs > 0 {
            eprintln!(
                "note: {missing_outputs} case(s) missing test-output/*.jxl — run \
                 run-tests.ps1 before verify."
            );
        }
        println!("{failures} of {} verification cases FAILED.", CASES.len());
        std::process::exit(1);
    }
}

fn name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn decode_jxl(path: &str) -> Result<DynamicImage, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("open: {e}"))?;
    let decoder = JxlDecoder::new(file).map_err(|e| format!("decoder init: {e}"))?;
    DynamicImage::from_decoder(decoder).map_err(|e| format!("decode: {e}"))
}

/// Bit-exact comparison for lossless cases, in the source's native sample
/// space: f32 sources compare as f32, 16-bit sources as u16, everything else
/// as u8. Comparing normalized f32 instead is not variant-stable: converting
/// the same u8 sample via different `DynamicImage` variants (e.g. an `Rgb8`
/// source vs a grayscale `Luma8` decode, as jixel emits for R=G=B inputs)
/// can differ by 1 ULP even when the integer samples are identical, which
/// produced false "NOT bit-exact" failures. Returns a description of the
/// largest absolute sample difference when any mismatch exists.
fn exact_mismatch(src: &DynamicImage, dec: &DynamicImage) -> Option<String> {
    match src {
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => {
            let a = src.to_rgba32f();
            let b = dec.to_rgba32f();
            let mut max_diff = 0.0f32;
            for (pa, pb) in a.pixels().zip(b.pixels()) {
                for ca in 0..4 {
                    let diff = (pa.0[ca] - pb.0[ca]).abs();
                    if diff > max_diff {
                        max_diff = diff;
                    }
                }
            }
            (max_diff != 0.0).then(|| format!("NOT bit-exact: max sample diff {max_diff}"))
        }
        DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_) => {
            let a = src.to_rgba16();
            let b = dec.to_rgba16();
            let mut max_diff = 0u16;
            for (pa, pb) in a.pixels().zip(b.pixels()) {
                for ca in 0..4 {
                    let diff = pa.0[ca].abs_diff(pb.0[ca]);
                    if diff > max_diff {
                        max_diff = diff;
                    }
                }
            }
            (max_diff != 0).then(|| format!("NOT bit-exact: max sample diff {max_diff} (16-bit)"))
        }
        _ => {
            let a = src.to_rgba8();
            let b = dec.to_rgba8();
            let mut max_diff = 0u8;
            for (pa, pb) in a.pixels().zip(b.pixels()) {
                for ca in 0..4 {
                    let diff = pa.0[ca].abs_diff(pb.0[ca]);
                    if diff > max_diff {
                        max_diff = diff;
                    }
                }
            }
            (max_diff != 0).then(|| format!("NOT bit-exact: max sample diff {max_diff} (8-bit)"))
        }
    }
}

/// Source fixture loader: `.jxl` fixtures go through jxl-oxide, the rest
/// through the `image` crate (which has no JXL decoder).
fn load_source(path: &str) -> Result<DynamicImage, String> {
    if path.to_ascii_lowercase().ends_with(".jxl") {
        decode_jxl(path)
    } else {
        image::open(path).map_err(|e| format!("source open: {e}"))
    }
}

fn run_case(case: &Case) -> Result<String, String> {
    let src = load_source(case.src)?;
    let dec = decode_jxl(case.jxl)?;

    if case.expect == Expect::DecodeOnly {
        return Ok(format!("decoded {}x{}", dec.width(), dec.height()));
    }

    if src.dimensions() != dec.dimensions() {
        return Err(format!(
            "dimension mismatch: source {}x{}, decoded {}x{}",
            src.width(),
            src.height(),
            dec.width(),
            dec.height()
        ));
    }

    let a = src.to_rgba32f();
    let b = dec.to_rgba32f();

    let mut max_diff = 0.0f32;
    let mut sq_err = 0.0f64;
    let mut n = 0u64;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        for ca in 0..4 {
            let va = pa.0[ca];
            let vb = pb.0[ca];
            let diff = (va - vb).abs();
            if diff > max_diff {
                max_diff = diff;
            }
            let df = f64::from(va) - f64::from(vb);
            sq_err += df * df;
            n += 1;
        }
    }
    let rmse = (sq_err / n as f64).sqrt();
    let psnr = if rmse > 0.0 {
        10.0 * (1.0 / (rmse * rmse)).log10()
    } else {
        f64::INFINITY
    };

    match case.expect {
        Expect::Exact => match exact_mismatch(&src, &dec) {
            None => Ok(format!(
                "lossless bit-exact ({}x{})",
                src.width(),
                src.height()
            )),
            Some(e) => Err(e),
        },
        _ => Ok(format!(
            "decoded {}x{}, PSNR {:.1} dB, max diff {:.4}",
            src.width(),
            src.height(),
            psnr,
            max_diff
        )),
    }
}
