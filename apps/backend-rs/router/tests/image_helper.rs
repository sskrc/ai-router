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

/// What a model is shown of a picture is a JPEG made again: upright, shrunk to
/// the edge it was told and no more, the alpha dropped, and no file when the
/// bytes are not a picture or the edge is not one.
#[test]
fn a_copy_for_a_model_is_a_jpeg_made_again_upright_and_no_larger_than_asked() {
    let work = Work::new("copy");
    // 6 wide and 2 high on disk, a quarter turn in the EXIF: upright it is 2 by 6, and past an edge of 3 it is shrunk to 1 by 3.
    let jpeg = jpeg_with_orientation(&RgbImage::from_pixel(6, 2, Rgb([200, 30, 30])), 6);
    let (ok, out, err) = work.run(&["copy", "--fd", "0", "--max-edge", "3", "--out", "copy.jpg"], &jpeg);
    assert!(ok, "{err}");
    assert_eq!(out, r#"{"width":1,"height":3}"#);
    let bytes = std::fs::read(work.path("copy.jpg")).unwrap();
    assert_eq!(&bytes[..3], &[0xFF, 0xD8, 0xFF], "a JPEG");
    assert_eq!(dimensions(&work.path("copy.jpg")), (1, 3));

    // Smaller than the edge is not enlarged; a picture with an alpha is flattened.
    let sprite = RgbaImage::from_pixel(4, 4, Rgba([9, 9, 9, 40]));
    let (ok, out, err) = work.run(&["copy", "--fd", "0", "--max-edge", "100", "--out", "sprite.jpg"], &encoded(&DynamicImage::ImageRgba8(sprite), ImageFormat::Png));
    assert!(ok, "{err}");
    assert_eq!(out, r#"{"width":4,"height":4}"#);

    let (ok, _, err) = work.run(&["copy", "--fd", "0", "--max-edge", "100", "--out", "never.jpg"], b"not a picture at all");
    assert!((!ok, err.as_str()) == (true, "unreadable") && !work.path("never.jpg").exists());
    let (ok, _, err) = work.run(&["copy", "--fd", "0", "--max-edge", "0", "--out", "zero.jpg"], &jpeg);
    assert!((!ok, err.as_str()) == (true, "failed") && !work.path("zero.jpg").exists());
    let (ok, _, _) = work.run(&["copy", "--fd", "0", "--max-edge", "100", "--out", "../escape.jpg"], &jpeg);
    assert!(!ok, "a name that is a path");
}

/// A copy as a PNG (what an engine that wants the alpha, or a flat picture, is sent): the alpha is kept, or
/// laid on a grey; upright and shrunk as for the JPEG; only the combinations that mean something are taken.
#[test]
fn a_copy_as_a_png_keeps_the_alpha_or_lays_it_on_a_grey() {
    let work = Work::new("copy-png");
    let mut sprite = RgbaImage::from_pixel(4, 2, Rgba([200, 100, 0, 255]));
    sprite.put_pixel(0, 0, Rgba([50, 60, 70, 0]));
    sprite.put_pixel(1, 0, Rgba([200, 100, 0, 128]));
    let source = encoded(&DynamicImage::ImageRgba8(sprite), ImageFormat::Png);

    // The alpha is kept.
    let (ok, out, err) = work.run(&["copy", "--fd", "0", "--max-edge", "100", "--format", "png", "--out", "keep.png"], &source);
    assert!(ok, "{err}");
    assert_eq!(out, r#"{"width":4,"height":2}"#);
    let kept = image::open(work.path("keep.png")).unwrap();
    assert!(kept.color().has_alpha() && kept.color().bits_per_pixel() == 32);
    assert_eq!(kept.to_rgba8().get_pixel(0, 0)[3], 0);

    // Laid on a grey of 128: what is transparent is that grey, half of it is half-way, and what is opaque is itself.
    let (ok, _, err) = work.run(&["copy", "--fd", "0", "--max-edge", "100", "--format", "png", "--matte", "128", "--out", "flat.png"], &source);
    assert!(ok, "{err}");
    let flat = image::open(work.path("flat.png")).unwrap();
    assert!(!flat.color().has_alpha() && flat.color().bits_per_pixel() == 24);
    let flat = flat.to_rgb8();
    assert_eq!(flat.get_pixel(0, 0).0, [128, 128, 128]);
    assert_eq!(flat.get_pixel(1, 0).0, [164, 114, 64]);
    assert_eq!(flat.get_pixel(3, 1).0, [200, 100, 0]);

    // An alpha that is opaque everywhere is not kept: an RGB PNG (an engine would read "has an alpha" as "cut out already").
    for opaque in [
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(3, 2, Rgba([9, 8, 7, 255]))),
        DynamicImage::ImageLumaA8(image::GrayAlphaImage::from_pixel(3, 2, image::LumaA([9, 255]))),
        DynamicImage::ImageRgba16(image::ImageBuffer::from_pixel(3, 2, Rgba([900u16, 800, 700, u16::MAX]))),
    ] {
        let (ok, out, err) = work.run(&["copy", "--fd", "0", "--max-edge", "100", "--format", "png", "--out", "opaque.png"], &encoded(&opaque, ImageFormat::Png));
        assert!(ok, "{err}");
        assert_eq!(out, r#"{"width":3,"height":2}"#);
        let copied = image::open(work.path("opaque.png")).unwrap();
        assert!(!copied.color().has_alpha() && copied.color().bits_per_pixel() == 24, "{:?}", opaque.color());
        std::fs::remove_file(work.path("opaque.png")).unwrap();
    }
    // One pixel that is not quite opaque keeps it.
    let mut almost = RgbaImage::from_pixel(3, 2, Rgba([9, 8, 7, 255]));
    almost.put_pixel(2, 1, Rgba([9, 8, 7, 254]));
    let (ok, _, err) = work.run(&["copy", "--fd", "0", "--max-edge", "100", "--format", "png", "--out", "almost.png"], &encoded(&DynamicImage::ImageRgba8(almost), ImageFormat::Png));
    assert!(ok, "{err}");
    assert_eq!(image::open(work.path("almost.png")).unwrap().to_rgba8().get_pixel(2, 1)[3], 254);

    // A picture with no alpha stays an RGB PNG; the long edge is cut as for the JPEG.
    let wide = encoded(&DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 4, Rgb([1, 2, 3]))), ImageFormat::Png);
    let (ok, out, err) = work.run(&["copy", "--fd", "0", "--max-edge", "4", "--format", "png", "--out", "rgb.png"], &wide);
    assert!(ok, "{err}");
    assert_eq!(out, r#"{"width":4,"height":2}"#);
    assert!(!image::open(work.path("rgb.png")).unwrap().color().has_alpha());

    // A grey with no PNG, a format that is not one, and a grey that is not a byte mean nothing.
    for args in [
        &["copy", "--fd", "0", "--max-edge", "100", "--matte", "128", "--out", "a.jpg"][..],
        &["copy", "--fd", "0", "--max-edge", "100", "--format", "gif", "--out", "a.gif"],
        &["copy", "--fd", "0", "--max-edge", "100", "--format", "png", "--matte", "300", "--out", "a.png"],
    ] {
        let (ok, _, _) = work.run(args, &source);
        assert!(!ok, "{args:?}");
    }
    assert!(!work.path("a.jpg").exists() && !work.path("a.gif").exists() && !work.path("a.png").exists());
}

/// A picture shrunk to the edge it was told keeps the colour of its transparent edge: the colour that lies under a
/// transparent pixel (here black) is not pulled in. With the alpha kept, the picture is premultiplied for the shrink and divided
/// again; laid on a grey, it is laid first and shrunk after.
#[test]
fn a_shrunk_copy_does_not_darken_a_transparent_edge() {
    for (n, under) in [[0u8, 0, 0], [0, 255, 0]].into_iter().enumerate() {
        let work = Work::new(&format!("copy-edge-{n}"));
        // 8 by 2: the left half is orange and opaque, the right half transparent (black, or green: what lies under a transparent pixel is nothing to see). Shrunk to 4 by 1, the pixel at the
        // edge of the two is partly transparent, and its colour is the orange.
        let mut sprite = RgbaImage::from_pixel(8, 2, Rgba([under[0], under[1], under[2], 0]));
        for y in 0..2 {
            for x in 0..4 {
                sprite.put_pixel(x, y, Rgba([200, 100, 0, 255]));
            }
        }
        let source = encoded(&DynamicImage::ImageRgba8(sprite), ImageFormat::Png);

        let (ok, out, err) = work.run(&["copy", "--fd", "0", "--max-edge", "4", "--format", "png", "--out", "keep.png"], &source);
        assert!(ok, "{err}");
        assert_eq!(out, r#"{"width":4,"height":1}"#);
        let kept = image::open(work.path("keep.png")).unwrap().to_rgba8();
        let near = |pixel: &Rgba<u8>, want: [u8; 3], slack: i32| (0..3).all(|c| (i32::from(pixel[c]) - i32::from(want[c])).abs() <= slack);
        assert_eq!(kept.get_pixel(0, 0).0, [200, 100, 0, 255]);
        let edge = kept.get_pixel(1, 0);
        assert!(edge[3] > 0 && edge[3] < 255, "the edge is partly transparent: {edge:?}");
        assert!(near(edge, [200, 100, 0], 3), "the edge is still orange: {edge:?}");
        assert_eq!(kept.get_pixel(3, 0)[3], 0);

        let (ok, _, err) = work.run(&["copy", "--fd", "0", "--max-edge", "4", "--format", "png", "--matte", "128", "--out", "flat.png"], &source);
        assert!(ok, "{err}");
        let flat = image::open(work.path("flat.png")).unwrap().to_rgb8();
        assert_eq!(flat.get_pixel(0, 0).0, [200, 100, 0]);
        // Between the orange and the grey, never darker than either channel's smaller end.
        let edge = flat.get_pixel(1, 0);
        assert!((128..=200).contains(&edge[0]) && (100..=128).contains(&edge[1]) && edge[2] <= 128, "{edge:?}");
        assert!(near(&Rgba([flat.get_pixel(3, 0)[0], flat.get_pixel(3, 0)[1], flat.get_pixel(3, 0)[2], 255]), [128, 128, 128], 1), "{:?}", flat.get_pixel(3, 0));
    }
}
