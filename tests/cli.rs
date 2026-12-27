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
