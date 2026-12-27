use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn cli(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jixel-cli"));
    cmd.current_dir(dir);
    cmd
}

fn rejected(output: Output) -> String {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn derived_output_preserves_jxl_input() {
    let dir = tempfile::tempdir().unwrap();
    for (name, example) in [("out.jxl", "out-new.jxl"), ("photo.jxl", "photo-new.jxl")] {
        let photo = dir.path().join(name);
        fs::copy("test-images/rgb.jxl", &photo).unwrap();
        let original = fs::read(&photo).unwrap();
        let err = rejected(cli(dir.path()).arg(name).output().unwrap());
        assert!(
            err.contains(name) && err.contains("same file") && err.contains(example),
            "{err}"
        );
        assert_eq!(fs::read(photo).unwrap(), original);
    }
}

#[test]
fn aliases_and_hard_links_preserve_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for name in ["rgb.png", "rgb.jpg", "rgb.jxl"] {
        let src = root.join(name);
        fs::copy(Path::new("test-images").join(name), &src).unwrap();
        let original = fs::read(&src).unwrap();
        let link = root.join("link.jxl");
        fs::hard_link(&src, &link).unwrap();
        for alias in [name, &format!("./{name}"), "link.jxl"] {
            let err = rejected(cli(root).args([name, alias]).output().unwrap());
            assert!(err.contains("same file"), "{err}");
            assert_eq!(fs::read(&src).unwrap(), original);
        }
        fs::remove_file(link).unwrap();
    }
    fs::copy("test-images/rgb.jxl", root.join("photo.JXL")).unwrap();
    if root.join("photo.jxl").try_exists().unwrap() {
        let err = rejected(cli(root).arg("photo.JXL").output().unwrap());
        assert!(err.contains("same file"), "{err}");
        assert_eq!(
            fs::read(root.join("photo.JXL")).unwrap(),
            include_bytes!("../test-images/rgb.jxl")
        );
    }
}

#[test]
fn non_file_destinations_are_rejected_before_opening_or_staging() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("folder")).unwrap();
    fs::copy("test-images/rgb.png", root.join("input.png")).unwrap();
    for input in ["input.png", "-"] {
        let err = rejected(cli(root).args([input, "folder"]).output().unwrap());
        assert!(
            err.contains("regular file") && err.contains("folder"),
            "{err}"
        );
        assert!(root.join("folder").is_dir());
    }
}

fn success(output: Output) -> Output {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn encode_stdout(dir: &Path, args: &[&str], flags: &[&str]) -> Vec<u8> {
    success(cli(dir).args(args).args(flags).output().unwrap()).stdout
}

#[test]
fn derived_png_output_replaces_only_the_named_link() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::copy("test-images/rgb.png", root.join("photo.png")).unwrap();
    let output = root.join("photo.jxl");
    fs::write(&output, b"old").unwrap();
    let other = root.join("other");
    fs::hard_link(&output, &other).unwrap();
    success(cli(root).arg("photo.png").output().unwrap());
    assert_eq!(fs::read(other).unwrap(), b"old");
    assert!(fs::read(output).unwrap().starts_with(&[0xff, 0x0a]));
}

#[cfg(windows)]
#[test]
fn blocked_replacement_preserves_destination_and_cleans_up() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::copy("test-images/rgb.jpg", root.join("photo.jpg")).unwrap();
    let output = root.join("old.jxl");
    fs::write(&output, b"old").unwrap();
    // Permit reads and writes, but deny the delete sharing needed for rename.
    let _lock = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&output)
        .unwrap();
    let err = rejected(cli(root).args(["photo.jpg", "old.jxl"]).output().unwrap());
    assert!(err.contains("old.jxl") && err.contains("replace"), "{err}");
    assert_eq!(fs::read(output).unwrap(), b"old");
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

#[test]
fn file_and_pipe_outputs_match() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let input = root.join("photo.png");
    fs::copy("test-images/rgb.png", &input).unwrap();
    let pipe = success(cli(root).args(["photo.png", "-"]).output().unwrap());
    assert!(pipe.stdout.starts_with(&[0xff, 0x0a]));
    assert!(!pipe.stderr.is_empty());
    success(
        cli(root)
            .args(["-", "out.jxl"])
            .stdin(fs::File::open(input).unwrap())
            .output()
            .unwrap(),
    );
    assert_eq!(fs::read(root.join("out.jxl")).unwrap(), pipe.stdout);
    assert!(rejected(cli(root).arg("-").output().unwrap()).contains("OUTPUT is required"));
    assert!(
        rejected(
            cli(root)
                .args(["photo.png", "missing/out.jxl"])
                .output()
                .unwrap()
        )
        .contains("missing/out.jxl")
    );
}

fn decode(jxl: &[u8]) -> image::DynamicImage {
    let decoder = jxl_oxide::integration::JxlDecoder::new(std::io::Cursor::new(jxl)).unwrap();
    image::DynamicImage::from_decoder(decoder).unwrap()
}

#[test]
fn lossless_pixel_inputs_preserve_samples_and_report_encoded_size() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = fs::read("test-images/rgb.jxl").unwrap();
    fs::write(root.join("in.jxl"), &original).unwrap();
    let pixels = decode(&original);
    for options in [
        &["-d", "0"][..],
        &["--fast-lossless"],
        &["-d", "0", "--gain-map", "in.jxl"],
    ] {
        let file = success(
            cli(root)
                .args(["in.jxl", "-", "-v"])
                .args(options)
                .output()
                .unwrap(),
        );
        let report = String::from_utf8(file.stderr).unwrap();
        assert!(
            report.contains(&format!("image, {} bytes", original.len())),
            "{report}"
        );
        let piped = success(
            cli(root)
                .args(["-", "-"])
                .args(options)
                .stdin(fs::File::open(root.join("in.jxl")).unwrap())
                .output()
                .unwrap(),
        );
        assert_eq!(piped.stdout, file.stdout);
        assert_eq!(decode(&file.stdout), pixels);
    }
}

#[test]
fn signed_options_work_with_a_real_gain_map() {
    let dir = Path::new("test-images");
    let encode =
        |flags: &[&str]| encode_stdout(dir, &["rgb.png", "-", "--gain-map", "gray.png"], flags);
    let separate = encode(&[
        "--gain_map_min",
        "-1",
        "--strip_alpha",
        "-1",
        "--num_threads",
        "-1",
    ]);
    assert_eq!(
        separate,
        encode(&["--gain_map_min=-1", "--strip_alpha=-1", "--num_threads=-1"])
    );
    assert!(
        encode(&["--gain_map_min", "-1.5"])
            .windows(4)
            .any(|w| w == b"jhgm")
    );
}

#[test]
fn jpeg_transcode_reconstructs_the_original_at_every_effort_tier_tested() {
    let original = include_bytes!("../test-images/rgb.jpg");
    let encode = |flags: &[&str]| encode_stdout(Path::new("test-images"), &["rgb.jpg", "-"], flags);
    for flags in [
        &[][..],
        &["-j", "1", "-e", "1"],
        &["-j", "1", "-e", "7"],
        &["-e", "9"],
        &["-e", "10"],
    ] {
        let bytes = encode(flags);
        assert_eq!(&bytes[4..8], b"JXL ");
        assert_eq!(decode(&bytes).width(), 128);
        let image = jxl_oxide::JxlImage::builder()
            .read(bytes.as_slice())
            .unwrap();
        let mut reconstructed = Vec::new();
        image.reconstruct_jpeg(&mut reconstructed).unwrap();
        assert_eq!(reconstructed, original);
    }
    let bare = encode(&["-j", "1", "--allow_jpeg_reconstruction", "0"]);
    assert!(bare.starts_with(&[0xff, 0x0a]));
    assert_eq!(decode(&bare), decode(&encode(&[])));
    assert_eq!(
        decode(&encode(&["-j", "0"])),
        image::load_from_memory(original).unwrap()
    );
}

#[test]
fn fast_lossless_thread_limits_produce_identical_multigroup_images() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let rgb16 = image::ImageBuffer::from_fn(768, 512, |x, y| {
        image::Rgb([(x * 97) as u16, (y * 173) as u16, ((x ^ y) * 53) as u16])
    });
    let full = image::DynamicImage::ImageRgb16(rgb16);
    for pixels in [image::DynamicImage::ImageRgb8(full.to_rgb8()), full] {
        pixels.save(root.join("input.png")).unwrap();
        let encode =
            |flags: &[&str]| encode_stdout(root, &["input.png", "-", "--fast-lossless"], flags);
        let default = encode(&[]);
        assert_eq!(decode(&default), pixels);
        for n in ["-1", "0", "1", "4"] {
            assert!(
                encode(&["--num_threads", n]) == default,
                "threads {n}, {:?}",
                pixels.color()
            );
        }
    }
}

#[test]
fn jpeg_metadata_overrides_fail_before_replacing_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = root.join("renamed.png");
    fs::copy("test-images/rgb.jpg", &source).unwrap();
    let output = root.join("old.jxl");
    fs::write(&output, b"old").unwrap();
    for (flag, value) in [
        ("--icc-profile", "missing.icc"),
        ("--orientation", "6"),
        ("--color-space", "srgb"),
        ("--color-space", "display-p3"),
        ("--exif", "missing.tif"),
        ("--xmp", "missing.xmp"),
        ("--gain-map", "missing.png"),
    ] {
        for mode in [
            &["renamed.png", "old.jxl"][..],
            &["renamed.png", "old.jxl", "-j", "1"],
            &["-", "old.jxl"],
        ] {
            let err = rejected(
                cli(root)
                    .args(mode)
                    .args([flag, value])
                    .stdin(fs::File::open(&source).unwrap())
                    .output()
                    .unwrap(),
            );
            assert!(
                err.contains(flag) && err.contains("-j 0") && err.contains("reconstruction"),
                "{err}"
            );
            assert_eq!(fs::read(&output).unwrap(), b"old");
        }
    }
    let rotated = success(
        cli(root)
            .args(["renamed.png", "-", "-j", "0", "--orientation", "6"])
            .output()
            .unwrap(),
    );
    assert_eq!(decode(&rotated.stdout).width(), 96);
    let err = rejected(
        cli(root)
            .args([
                "renamed.png",
                "-",
                "-j",
                "0",
                "--icc-profile",
                "missing.icc",
            ])
            .output()
            .unwrap(),
    );
    assert!(
        err.contains("Failed to read ICC profile") && err.contains("missing.icc"),
        "{err}"
    );
}

#[test]
fn png_defaults_to_srgb_for_both_pixel_encoders() {
    for mode in [&[][..], &["--fast-lossless"]] {
        let dir = Path::new("test-images");
        assert_eq!(
            encode_stdout(dir, &["rgb.png", "-"], mode),
            encode_stdout(dir, &["rgb.png", "-", "--color-space", "srgb"], mode)
        );
    }
}

#[test]
fn lossy_jpeg_diagnostic_gives_working_pixel_options() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::copy("test-images/rgb.jpg", root.join("hdr.jpg")).unwrap();
    let err = rejected(
        cli(root)
            .args(["hdr.jpg", "out.jxl", "-e", "9", "--arbiter", "cvvdp"])
            .output()
            .unwrap(),
    );
    assert!(
        err.contains("-j 0 -d 1") && err.contains("reconstruction"),
        "{err}"
    );
    success(
        cli(root)
            .args([
                "hdr.jpg",
                "out.jxl",
                "-j",
                "0",
                "-d",
                "1",
                "-e",
                "9",
                "--arbiter",
                "cvvdp",
            ])
            .output()
            .unwrap(),
    );
    assert_eq!(
        decode(&fs::read(root.join("out.jxl")).unwrap()).width(),
        128
    );
}

#[test]
fn missing_gain_map_diagnostics_use_accepted_flag_names() {
    for args in [
        &["--gain-map-alternate-color-space", "srgb"][..],
        &["--gain-map-lossless"],
        &["--gain_map_min", "-1"],
    ] {
        let err = rejected(
            cli(Path::new("test-images"))
                .args(["rgb.png", "-"])
                .args(args)
                .output()
                .unwrap(),
        );
        assert!(
            err.contains(&format!("{} requires --gain-map", args[0])),
            "{err}"
        );
    }
}

#[test]
fn help_version_and_quiet_binary_output() {
    let dir = Path::new("test-images");
    for flag in ["-h", "--help", "--version"] {
        let out = success(cli(dir).arg(flag).output().unwrap());
        assert!(out.stderr.is_empty());
        let msg = String::from_utf8(out.stdout).unwrap();
        if flag == "--version" {
            assert!(msg.contains(env!("CARGO_PKG_VERSION")));
        } else {
            assert!(msg.contains("--num_threads") && msg.contains("--gain_map_min"));
            assert!(msg.contains("different output"));
        }
    }
    let out = success(cli(dir).args(["rgb.png", "-", "--quiet"]).output().unwrap());
    assert!(out.stderr.is_empty());
    assert!(out.stdout.starts_with(&[0xff, 0x0a]));
    assert_eq!(decode(&out.stdout).width(), 128);
}

#[test]
fn broken_stdout_reports_a_write_error() {
    use std::io::Write;
    use std::process::Stdio;

    // Hold input until the read end of stdout is closed to avoid a race.
    let mut child = cli(Path::new("test-images"))
        .args(["-", "-", "--quiet"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    child
        .stdin
        .take()
        .unwrap()
        .write_all(include_bytes!("../test-images/rgb.png"))
        .unwrap();
    let err = rejected(child.wait_with_output().unwrap());
    assert!(err.contains("stdout"), "{err}");
}

#[test]
fn alpha_modes_preserve_the_expected_channels() {
    let dir = Path::new("test-images");
    for (file, opaque) in [("rgba_opaque.png", true), ("rgba.png", false)] {
        let original = image::open(dir.join(file)).unwrap();
        let rgb = image::DynamicImage::ImageRgb8(original.to_rgb8());
        for flags in [&[][..], &["--lossless"], &["--fast-lossless"]] {
            let lossy = flags.is_empty();
            for (value, strip) in [
                ("-1", opaque && lossy),
                ("0", false),
                ("1", true),
                ("2", opaque),
            ] {
                let out = encode_stdout(dir, &[file, "-", "--strip_alpha", value], flags);
                let decoded = decode(&out);
                assert_eq!(decoded.has_alpha(), !strip, "{file} {flags:?} {value}");
                if !lossy {
                    assert_eq!(&decoded, if strip { &rgb } else { &original });
                }
            }
        }
    }
    let error = rejected(
        cli(dir)
            .args(["rgbaf.exr", "-", "--fast-lossless", "--strip_alpha=1"])
            .output()
            .unwrap(),
    );
    assert!(error.contains("float"), "{error}");
}

#[test]
fn gain_maps_ignore_alpha_at_native_depth() {
    use image::DynamicImage::*;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::copy("test-images/rgb.png", root.join("base.png")).unwrap();
    let rgba = image::open("test-images/rgba16.png").unwrap();
    let la = image::open("test-images/graya16.png").unwrap();
    for (with, without) in [
        (ImageRgba8(rgba.to_rgba8()), ImageRgb8(rgba.to_rgb8())),
        (ImageLumaA8(la.to_luma_alpha8()), ImageLuma8(la.to_luma8())),
        (ImageRgba16(rgba.to_rgba16()), ImageRgb16(rgba.to_rgb16())),
        (
            ImageLumaA16(la.to_luma_alpha16()),
            ImageLuma16(la.to_luma16()),
        ),
    ] {
        let encode = |map: image::DynamicImage| {
            map.save(root.join("map.png")).unwrap();
            assert_eq!(
                image::open(root.join("map.png")).unwrap().color(),
                map.color()
            );
            encode_stdout(
                root,
                &["base.png", "-", "--strip_alpha=0", "-d0"],
                &["--gain-map", "map.png", "--gain-map-lossless"],
            )
        };
        let reference = encode(without);
        assert!(reference.windows(4).any(|w| w == b"jhgm"));
        assert!(encode(with) == reference);
    }
}

#[test]
fn no_clobber_protects_existing_destinations_before_reading_input() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::copy("test-images/rgb.png", root.join("photo.png")).unwrap();
    fs::hard_link(root.join("photo.png"), root.join("alias.jxl")).unwrap();
    let output = root.join("photo.jxl");
    fs::write(&output, b"old").unwrap();
    for args in [
        &["photo.png"][..],
        &["photo.png", "photo.jxl"],
        &["-", "photo.jxl"],
        &["missing.png", "photo.jxl"],
    ] {
        let err = rejected(cli(root).args(args).arg("--no-clobber").output().unwrap());
        assert!(
            err.contains("already exists") && err.contains("photo.jxl"),
            "{err}"
        );
        assert_eq!(fs::read(&output).unwrap(), b"old");
    }
    for (input, target, message) in [
        ("photo.png", "alias.jxl", "same file"),
        ("-", "-", "stdout"),
        ("photo.png", "absent/out.jxl", "absent"),
    ] {
        let err = rejected(
            cli(root)
                .args([input, target, "--no-clobber"])
                .output()
                .unwrap(),
        );
        assert!(err.contains(message), "{err}");
    }
    fs::remove_file(&output).unwrap();
    success(
        cli(root)
            .args(["photo.png", "--no-clobber"])
            .output()
            .unwrap(),
    );
    assert_eq!(decode(&fs::read(&output).unwrap()).width(), 128);
    assert_eq!(fs::read_dir(root).unwrap().count(), 3);
}

#[cfg(any(unix, windows))]
#[test]
fn no_clobber_rejects_dangling_links() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let link = root.join("link.jxl");
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_file("missing", &link) {
        if e.raw_os_error() == Some(1314) {
            return;
        } // No symlink privilege
        panic!("{e}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink("missing", &link).unwrap();
    let err = rejected(
        cli(root)
            .args(["-", "link.jxl", "--no-clobber"])
            .output()
            .unwrap(),
    );
    assert!(err.contains("already exists"), "{err}");
    assert!(link.is_symlink());
}

#[test]
fn json_reports_completed_encodes_and_primary_input_size() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (file, flags, mode, depth) in [
        ("rgb.png", &[][..], "vardct", 8),
        ("rgb.png", &["-m", "2", "-e", "9"], "auto", 8),
        ("rgb.png", &["-m1", "-e9"], "modular", 8),
        ("rgba16.png", &["-d0"], "lossless", 16),
        ("rgbaf.exr", &["-d0"], "lossless", 32),
        ("rgb16.png", &["--fast-lossless"], "fast-lossless", 16),
        ("rgb.jpg", &[], "jpeg-transcode", 0),
    ] {
        let source = Path::new("test-images").join(file);
        let input = if depth == 0 { "-" } else { "café 图片.png" };
        if input != "-" {
            fs::copy(&source, root.join(input)).unwrap();
        }
        let output = "résultat 色.jxl";
        let result = success(
            cli(root)
                .args([input, output, "--json", "--num_threads=3"])
                .args(flags)
                .stdin(fs::File::open(&source).unwrap())
                .output()
                .unwrap(),
        );
        assert!(result.stderr.is_empty(), "{result:?}");
        assert!(result.stdout.ends_with(b"\n"));
        assert_eq!(result.stdout.iter().filter(|&&c| c == b'\n').count(), 1);
        let r: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(r.as_object().unwrap().len(), 17);
        assert_eq!(r["schema_version"], 1);
        assert_eq!(r["input"], input);
        assert_eq!(r["output"], output);
        assert_eq!(r["mode"], mode);
        assert_eq!(r["thread_limit"], 3);
        let size = fs::metadata(root.join(output)).unwrap().len();
        let original = fs::metadata(source).unwrap().len();
        assert_eq!(r["output_bytes"], size);
        assert_eq!(r["input_bytes"], original);
        let savings = r["savings_percent"].as_f64().unwrap();
        assert!((savings - (original as f64 - size as f64) * 100.0 / original as f64).abs() < 1e-8);
        if mode == "fast-lossless" {
            assert!(savings < 0.0);
            assert!(r["effort"].is_null());
        } else {
            assert_eq!(
                r["effort"],
                if matches!(mode, "auto" | "modular") {
                    9
                } else {
                    7
                }
            );
        }
        let ms = r["elapsed_ms"].as_f64().unwrap();
        assert!((0.0..=ms).contains(&r["encode_ms"].as_f64().unwrap()));
        if depth == 0 {
            for key in [
                "width",
                "height",
                "bit_depth",
                "distance",
                "bpp",
                "mp_per_s",
            ] {
                assert!(r.get(key).unwrap().is_null());
            }
        } else {
            assert_eq!(r["width"], 128);
            assert_eq!(r["height"], 96);
            assert_eq!(r["bit_depth"], depth);
            assert_eq!(
                r["distance"],
                if matches!(mode, "lossless" | "fast-lossless") {
                    0.0
                } else {
                    1.0
                }
            );
            assert!((r["bpp"].as_f64().unwrap() - size as f64 / 1536.0).abs() < 1e-8);
            assert!((r["mp_per_s"].as_f64().unwrap() * ms - 12.288).abs() < 1e-8);
        }
    }
}

#[test]
fn stats_keep_binary_stdout_clean_even_with_verbose() {
    let dir = Path::new("test-images");
    for input in ["rgb.png", "rgb.jpg"] {
        let quiet = encode_stdout(dir, &[input, "-"], &["--quiet"]);
        let result = success(
            cli(dir)
                .args([input, "-", "--stats", "-v"])
                .output()
                .unwrap(),
        );
        assert!(quiet == result.stdout);
        let stats = String::from_utf8(result.stderr).unwrap();
        for field in [
            "bytes",
            "Savings",
            "Thread limit",
            "Elapsed",
            "Encode",
            &quiet.len().to_string(),
        ] {
            assert!(stats.contains(field), "{stats}");
        }
        assert!(!stats.contains("Compressed to"));
        assert_eq!(stats.contains("MP/s"), input.ends_with("png"));
    }
}

#[test]
fn report_conflicts_and_failed_commits_emit_no_success() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for flags in [
        ["--stats", "--json"],
        ["--quiet", "--stats"],
        ["--json", "--quiet"],
        ["--json", "-v"],
    ] {
        let err = rejected(
            cli(root)
                .args(["-", "out.jxl"])
                .args(flags)
                .output()
                .unwrap(),
        );
        assert!(err.contains("cannot be used with"), "{err}");
    }
    let err = rejected(cli(root).args(["-", "-", "--json"]).output().unwrap());
    assert!(err.contains("file") && err.contains("--stats"), "{err}");
    for flag in ["--stats", "--json"] {
        let err = rejected(
            cli(root)
                .args(["-", "missing/out.jxl", flag])
                .stdin(fs::File::open("test-images/rgb.jpg").unwrap())
                .output()
                .unwrap(),
        );
        assert!(err.contains("stage") && !err.contains("Savings"), "{err}");
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn broken_json_pipe_reports_committed_file() {
    use std::io::Write;
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let mut child = cli(dir.path())
        .args(["-", "out.jxl", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    child
        .stdin
        .take()
        .unwrap()
        .write_all(include_bytes!("../test-images/rgb.jpg"))
        .unwrap();
    let err = rejected(child.wait_with_output().unwrap());
    assert!(
        err.contains("already committed") && err.contains("stdout"),
        "{err}"
    );
    assert_eq!(
        decode(&fs::read(dir.path().join("out.jxl")).unwrap()).width(),
        128
    );
}

#[test]
fn grouped_help_and_equivalent_spellings() {
    let root = Path::new("test-images");
    let help =
        |flag| String::from_utf8(success(cli(root).arg(flag).output().unwrap()).stdout).unwrap();
    let short = help("-h");
    let long = help("--help");
    for heading in [
        "Quality",
        "JPEG",
        "Performance",
        "Progressive encoding",
        "Color and metadata",
        "HDR gain maps",
        "Advanced settings",
        "Output and reporting",
    ] {
        for text in [&short, &long] {
            assert!(text.contains(&format!("{heading}:")), "{heading}");
        }
    }
    assert!(short.len() < long.len());
    assert!(long.contains("UltraFast"));
    let encode = |options: &[&str]| encode_stdout(root, &["rgba.png", "-"], options);
    assert!(
        encode(&[
            "--gain-map",
            "gray16.png",
            "--gain_map_min=-1",
            "--strip_alpha=1"
        ]) == encode(&[
            "--gain_map",
            "gray16.png",
            "--gain-map-min",
            "-1",
            "--strip-alpha",
            "1"
        ])
    );
    assert!(
        encode(&["--fast_lossless", "--num-threads=-1"])
            == encode(&["--fast-lossless", "--num_threads", "-1"])
    );
}

#[test]
fn fast_lossless_embeds_exact_sidecars_and_preserves_pixels() {
    // Little-endian TIFF, one Orientation SHORT (normal), no next IFD.
    let tiff = b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x01\0\0\0\0\0\0\0";
    let xmp = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/></x:xmpmeta>"#;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("meta.tif"), tiff).unwrap();
    fs::write(root.join("meta.xmp"), xmp).unwrap();
    for name in [
        "rgb.png",
        "rgba.png",
        "graya16.png",
        "rgba16.png",
        "rgb.jpg",
    ] {
        let source = root.join(name);
        fs::copy(Path::new("test-images").join(name), &source).unwrap();
        let pixels = image::open(&source).unwrap();
        let encode = |flags: &[&str]| {
            encode_stdout(
                root,
                &[name, "-", "--fast-lossless", "-j0", "--num_threads=2"],
                flags,
            )
        };
        let bare = encode(&[]);
        assert!(bare.starts_with(&[0xff, 0x0a]));
        for (exif, xml) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut flags = vec![];
            if exif {
                flags.extend(["--exif", "meta.tif"]);
            }
            if xml {
                flags.extend(["--xmp", "meta.xmp"]);
            }
            let bytes = encode(&flags);
            if exif || xml {
                assert_eq!(&bytes[4..8], b"JXL ");
            } else {
                assert!(bytes == bare);
            }
            assert!(decode(&bytes) == pixels, "{name} {flags:?}");
            let image = jxl_oxide::JxlImage::builder()
                .read(bytes.as_slice())
                .unwrap();
            let boxes = image.aux_boxes();
            let actual = boxes.first_exif().unwrap();
            if exif {
                let data = actual.unwrap();
                assert_eq!(data.tiff_header_offset(), 0);
                assert_eq!(data.payload(), tiff);
            } else {
                assert!(actual.is_not_found());
            }
            if xml {
                assert_eq!(boxes.first_xml().unwrap(), xmp);
            } else {
                assert!(boxes.first_xml().is_not_found());
            }
        }
    }
}

#[test]
fn sidecar_failures_and_unsupported_maps_preserve_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let output = root.join("out.jxl");
    fs::write(&output, b"old").unwrap();
    fs::copy("test-images/rgb.png", root.join("in.png")).unwrap();
    fs::create_dir(root.join("unreadable")).unwrap();
    for flag in ["--exif", "--xmp"] {
        for file in ["missing", "unreadable"] {
            for mode in ["--fast-lossless", "--lossless"] {
                let err = rejected(
                    cli(root)
                        .args(["in.png", "out.jxl", mode, flag, file])
                        .output()
                        .unwrap(),
                );
                assert!(
                    err.contains(file) && err.contains(&flag[2..].to_uppercase()),
                    "{err}"
                );
                assert_eq!(fs::read(&output).unwrap(), b"old");
            }
        }
    }
    let err = rejected(
        cli(root)
            .args([
                "in.png",
                "out.jxl",
                "--fast-lossless",
                "--gain-map",
                "in.png",
            ])
            .output()
            .unwrap(),
    );
    assert!(err.contains("--gain-map") && err.contains("--fast-lossless"));
    assert_eq!(fs::read(output).unwrap(), b"old");
}
