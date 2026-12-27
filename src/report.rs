//! Scalar measurements for the completed output. JPEG transcoding skips pixel decoding.
use std::io::{self, Write};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::DynamicImage;
use serde::Serialize;

use crate::{Args, Coding, ModularArg, OutputTarget};

pub struct Encoded {
    pub bytes: Vec<u8>,
    layout: Option<(u32, u32, u8)>,
    thread_limit: usize,
    encode_time: Duration,
}

impl Encoded {
    pub fn measure(
        image: Option<&DynamicImage>,
        thread_limit: usize,
        encode: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let layout = image.map(|img| {
            let color = img.color();
            (
                img.width(),
                img.height(),
                color.bits_per_pixel() as u8 / color.channel_count(),
            )
        });
        let start = Instant::now();
        let bytes = encode()?;
        Ok(Self {
            bytes,
            layout,
            thread_limit,
            encode_time: start.elapsed(),
        })
    }

    pub fn pixels(&self) -> usize {
        self.layout.map_or(0, |(w, h, _)| w as usize * h as usize)
    }

    pub fn report(
        &self,
        args: &Args,
        target: &OutputTarget,
        coding: &Coding,
        input_bytes: usize,
        elapsed: Duration,
    ) -> Report {
        let mode = if coding.lossless_jpeg {
            "jpeg-transcode"
        } else if args.fast_lossless {
            "fast-lossless"
        } else if coding.lossless {
            "lossless"
        } else {
            match args.modular() {
                ModularArg::Vardct => "vardct",
                ModularArg::Modular => "modular",
                ModularArg::Auto => "auto",
            }
        };
        let output_bytes = self.bytes.len();
        let pixels = self.pixels() as f64;
        let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
        Report {
            schema_version: 1,
            input: args.input.display().to_string(),
            output: match target {
                OutputTarget::File(path) => path.display().to_string(),
                OutputTarget::Stdout => "-".into(),
            },
            mode,
            input_bytes,
            output_bytes,
            savings_percent: (input_bytes != 0)
                .then(|| 100.0 * (1.0 - output_bytes as f64 / input_bytes as f64)),
            width: self.layout.map(|l| l.0),
            height: self.layout.map(|l| l.1),
            bit_depth: self.layout.map(|l| l.2),
            distance: (!coding.lossless_jpeg).then_some(coding.distance),
            effort: (!args.fast_lossless).then(|| args.effort()),
            thread_limit: self.thread_limit,
            elapsed_ms,
            encode_ms: self.encode_time.as_secs_f64() * 1000.0,
            bpp: (pixels > 0.0).then(|| output_bytes as f64 * 8.0 / pixels),
            mp_per_s: (pixels > 0.0 && elapsed_ms > 0.0).then(|| pixels / (elapsed_ms * 1000.0)),
        }
    }
}

#[derive(Serialize)]
pub struct Report {
    schema_version: u8,
    input: String,
    output: String,
    mode: &'static str,
    input_bytes: usize,
    output_bytes: usize,
    savings_percent: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
    bit_depth: Option<u8>,
    distance: Option<f32>,
    effort: Option<u32>,
    thread_limit: usize,
    elapsed_ms: f64,
    encode_ms: f64,
    bpp: Option<f64>,
    mp_per_s: Option<f64>,
}

impl Report {
    pub fn json(&self) -> Result<()> {
        let mut stdout = io::stdout().lock();
        let line = serde_json::to_string(self)?;
        writeln!(stdout, "{line}")
            .and_then(|()| stdout.flush())
            .context("Output already committed, but writing JSON to stdout failed")
    }

    pub fn stats(&self) -> Result<()> {
        self.write_stats(io::stderr().lock())
            .context("Output already committed, but writing statistics to stderr failed")
    }

    fn write_stats(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(out, "Input: {} ({} bytes)", self.input, self.input_bytes)?;
        writeln!(out, "Output: {} ({} bytes)", self.output, self.output_bytes)?;
        if let Some(savings) = self.savings_percent {
            writeln!(out, "Savings: {savings:.2}%")?;
        }
        if let (Some(w), Some(h), Some(depth)) = (self.width, self.height, self.bit_depth) {
            writeln!(out, "Image: {w}x{h}, {depth} bits per sample")?;
        }
        writeln!(out, "Mode: {}", self.mode)?;
        if let Some(d) = self.distance {
            writeln!(out, "Distance: {d}")?;
        }
        if let Some(e) = self.effort {
            writeln!(out, "Effort: {e}")?;
        }
        writeln!(out, "Thread limit: {}", self.thread_limit)?;
        writeln!(
            out,
            "Elapsed: {:.3} ms, Encode: {:.3} ms",
            self.elapsed_ms, self.encode_ms
        )?;
        if let Some(bpp) = self.bpp {
            writeln!(out, "Density: {bpp:.3} bpp")?;
        }
        if let Some(speed) = self.mp_per_s {
            writeln!(out, "Throughput: {speed:.2} MP/s")?;
        }
        out.flush()
    }
}
