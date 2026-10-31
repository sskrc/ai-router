//! The picture child as the router runs it: a program, started with a file
//! handed over as a descriptor (here its stdin, descriptor 0), working in a
//! directory of its own, answering with a line of JSON or a code on stderr.
//! (The unit tests next to its source check what each command does; these check
//! what the router depends on of the program as a whole.)

use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Work(PathBuf);

impl Work {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ai-router-image-it-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Work(path)
    }

    /// The child with `args`, `input` as descriptor 0, in this directory.
    fn run(&self, args: &[&str], input: &[u8]) -> (bool, String, String) {
        let file = self.0.join("source");
        std::fs::write(&file, input).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_ai_router_image"))
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::from(std::fs::File::open(&file).unwrap()))
            .output()
            .unwrap();
        (output.status.success(), String::from_utf8_lossy(&output.stdout).trim().to_string(), String::from_utf8_lossy(&output.stderr).trim().to_string())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn encoded(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// A JPEG with an EXIF segment that says its orientation is `orientation`.
fn jpeg_with_orientation(image: &RgbImage, orientation: u16) -> Vec<u8> {
    let jpeg = encoded(&DynamicImage::ImageRgb8(image.clone()), ImageFormat::Jpeg);
    let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    exif.extend_from_slice(&orientation.to_be_bytes());
    exif.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&exif);
    out.extend_from_slice(&jpeg[2..]);
    out
}

fn dimensions(path: &Path) -> (u32, u32) {
    image::image_dimensions(path).unwrap()
}

#[test]
fn the_size_is_answered_from_the_header() {
    let work = Work::new("size");
    let (ok, out, _) = work.run(&["size", "--fd", "0"], &encoded(&DynamicImage::ImageRgb8(RgbImage::new(12, 7)), ImageFormat::Png));
    assert!(ok);
    assert_eq!(out, r#"{"width":12,"height":7}"#);
}

#[test]
fn bytes_that_are_not_a_picture_end_with_a_code_and_make_no_file() {
    let work = Work::new("junk");
    for command in [&["size", "--fd", "0"][..], &["prepare", "--fd", "0", "--max-pixels", "100", "--out", "input.png", "--alpha", "alpha.png"][..]] {
        let (ok, out, err) = work.run(command, b"MZ this is a program, not a picture");
        assert_eq!((ok, out.as_str(), err.as_str()), (false, "", "unreadable"), "{command:?}");
    }
    assert!(!work.path("input.png").exists());
}

#[test]
fn a_command_that_is_not_one_ends_with_failed() {
    let work = Work::new("odd");
    for command in [&["fly"][..], &["size"][..], &["prepare", "--fd", "0"][..], &["size", "--fd", "0", "--surprise", "1"][..]] {
        let (ok, _, err) = work.run(command, b"x");
        assert_eq!((ok, err.as_str()), (false, "failed"), "{command:?}");
    }
}

#[test]
fn a_picture_comes_out_upright_as_rgb_with_its_alpha_set_aside() {
    // 6 wide and 2 high on disk, and a quarter turn in the EXIF (6): upright it is 2 wide and 6 high.
    let work = Work::new("upright");
    let jpeg = jpeg_with_orientation(&RgbImage::from_pixel(6, 2, Rgb([200, 30, 30])), 6);
    let (ok, out, err) = work.run(&["prepare", "--fd", "0", "--max-pixels", "1000", "--out", "input.png", "--alpha", "alpha.png"], &jpeg);
    assert!(ok, "{err}");
    assert_eq!(out, r#"{"width":2,"height":6,"alpha":false}"#);
    assert_eq!(dimensions(&work.path("input.png")), (2, 6));
    assert!(!work.path("alpha.png").exists());

    let mut sprite = RgbaImage::from_pixel(3, 3, Rgba([9, 9, 9, 255]));
    sprite.put_pixel(1, 1, Rgba([9, 9, 9, 40]));
    let (ok, out, err) = work.run(&["prepare", "--fd", "0", "--max-pixels", "1000", "--out", "sprite.png", "--alpha", "sprite-alpha.png"], &encoded(&DynamicImage::ImageRgba8(sprite), ImageFormat::Png));
    assert!(ok, "{err}");
    assert_eq!(out, r#"{"width":3,"height":3,"alpha":true}"#);
    assert_eq!(image::open(work.path("sprite.png")).unwrap().color(), image::ColorType::Rgb8);
    assert_eq!(image::open(work.path("sprite-alpha.png")).unwrap().to_luma8().get_pixel(1, 1)[0], 40);
}

#[test]
fn the_alpha_goes_back_on_the_output_of_the_model() {
    let work = Work::new("merge");
    let mut sprite = RgbaImage::from_pixel(2, 2, Rgba([50, 60, 70, 255]));
    sprite.put_pixel(0, 0, Rgba([50, 60, 70, 0]));
    let (ok, _, err) = work.run(&["prepare", "--fd", "0", "--max-pixels", "100", "--out", "input.png", "--alpha", "alpha.png"], &encoded(&DynamicImage::ImageRgba8(sprite), ImageFormat::Png));
    assert!(ok, "{err}");
    // What the model would make: the input twice the size.
    let doubled = image::open(work.path("input.png")).unwrap().resize_exact(4, 4, image::imageops::FilterType::Nearest);
    doubled.save(work.path("output.png")).unwrap();
    let (ok, out, err) = work.run(&["merge", "--image", "output.png", "--alpha", "alpha.png", "--out", "final.png"], b"");
    assert!(ok, "{err}");
    assert_eq!(out, r#"{"width":4,"height":4}"#);
    let merged = image::open(work.path("final.png")).unwrap().to_rgba8();
    // The alpha is enlarged with the picture (Lanczos), so the edges ring a little.
    assert_eq!(merged.get_pixel(0, 0)[3], 0);
    assert!(merged.get_pixel(3, 3)[3] > 230, "{}", merged.get_pixel(3, 3)[3]);
}

#[test]
fn a_name_that_is_a_path_is_refused() {
    let work = Work::new("path");
    let png = encoded(&DynamicImage::ImageRgb8(RgbImage::new(2, 2)), ImageFormat::Png);
    let (ok, _, err) = work.run(&["prepare", "--fd", "0", "--max-pixels", "100", "--out", "../escaped.png", "--alpha", "alpha.png"], &png);
    assert_eq!((ok, err.as_str()), (false, "failed"));
    assert!(!work.0.parent().unwrap().join("escaped.png").exists());
}
