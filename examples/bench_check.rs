//! Check native input layout and each distinct benchmark output outside timed runs.
use anyhow::{Result, ensure};
use image::{DynamicImage, GenericImageView};
use jxl_oxide::integration::JxlDecoder;
use std::fs::File;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().expect("input path");
    let src = image::open(&path)?;
    println!("{} {} {:?}", src.width(), src.height(), src.color());
    if let Some(output) = args.next() {
        let dec = DynamicImage::from_decoder(JxlDecoder::new(File::open(&output)?)?)?;
        ensure!(src.dimensions() == dec.dimensions(), "dimension mismatch");
        let check = args.next().expect("check mode");
        if check == "jpeg" {
            let mut original = Vec::new();
            jxl_oxide::JxlImage::builder()
                .open(output)
                .and_then(|image| image.reconstruct_jpeg(&mut original))
                .map_err(anyhow::Error::from_boxed)?;
            ensure!(
                original == std::fs::read(path)?,
                "JPEG reconstruction mismatch"
            );
        } else if check != "lossy" {
            let expected = if check == "rgb" {
                DynamicImage::ImageRgb8(src.into_rgb8())
            } else {
                ensure!(check == "exact", "unknown check mode");
                src
            };
            ensure!(
                expected.color() == dec.color() && expected.as_bytes() == dec.as_bytes(),
                "sample mismatch ({:?} vs {:?})",
                expected.color(),
                dec.color()
            );
        }
    }
    Ok(())
}
