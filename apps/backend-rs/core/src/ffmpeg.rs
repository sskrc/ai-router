//! The one way this crate starts ffmpeg and ffprobe on a file
//! (security-review-2026-10-06.md SR-5, SR-44).
//!
//! Given a bare path, ffmpeg picks the demuxer from the file's bytes, and a
//! few demuxers go on to open files the input names. A blob that began
//! `ffconcat version 1.0` and listed another blob's uuid made the concat
//! demuxer read that blob from the same pool directory, and converting it
//! handed back someone else's video. So every file ffmpeg or ffprobe reads
//! goes in through [`Converter::ffmpeg_input`]: the demuxer must be one of
//! [`DEMUXERS`], and the input opens through the `fd` protocol only, as a
//! descriptor this process opened. ffmpeg runs as the converter user
//! (`common::converter`), which cannot open a user's file by its path.
//!
//! The commands come from [`ffmpeg`] / [`ffprobe`] and from nowhere else. A
//! test reads the crate's source and fails on any other code that names
//! either program or writes an `-i` of its own.

use crate::converter::Converter;
use std::os::fd::RawFd;
use std::path::Path;
use std::sync::OnceLock;

/// The demuxers ffmpeg may pick for a file we hand it: every demuxer of the
/// ffmpeg builds we run (6.1 on the CI runner, 8.0 in the setup's
/// container), but those in [`LEFT_OUT`]. A demuxer missing from both lists
/// (a newer ffmpeg's) is refused until someone looks at it;
/// `every_installed_demuxer_is_sorted` names it.
///
/// Each entry is a demuxer's first name: ffmpeg matches `mov` against
/// `mov,mp4,m4a,3gp,3g2,mj2`.
///
/// `image2` stays. It reads a sequence only when the file name holds a
/// `%d`, and only next to the input. Pool blobs are named by uuid (and,
/// having no extension, never reach `image2`); a file of an `fs` backend
/// with such a name reads its neighbours in the same folder of the same
/// backend. `mov` stays too: it follows a file's data references only with
/// `enable_drefs`, which is off.
pub const DEMUXERS: &[&str] = &[
    "3dostr", "4xm", "aa", "aac", "aax", "ac3", "ac4", "ace", "acm", "act", "adf", "adp", "ads",
    "adx", "aea", "afc", "aiff", "aix", "alaw", "alias_pix", "alp", "amr", "amrnb", "amrwb", "anm",
    "apac", "apc", "ape", "apm", "apng", "aptx", "aptx_hd", "apv", "aqtitle", "argo_asf",
    "argo_brp", "argo_cvg", "asf", "asf_o", "ass", "ast", "au", "av1", "avi", "avr", "avs", "avs2",
    "avs3", "bethsoftvid", "bfi", "bfstm", "bin", "bink", "binka", "bit", "bitpacked", "bmp_pipe",
    "bmv", "boa", "bonk", "brender_pix", "brstm", "c93", "caf", "cavsvideo", "cdg", "cdxl", "cine",
    "codec2", "codec2raw", "cri_pipe", "data", "daud", "dcstr", "dds_pipe", "derf", "dfa", "dfpwm",
    "dhav", "dirac", "dnxhd", "dpx_pipe", "dsf", "dsicin", "dss", "dts", "dtshd", "dv", "dvbsub",
    "dvbtxt", "dxa", "ea", "ea_cdata", "eac3", "epaf", "evc", "exr_pipe", "f32be", "f32le",
    "f64be", "f64le", "ffmetadata", "film_cpk", "filmstrip", "fits", "flac", "flic", "flv", "frm",
    "fsb", "fwse", "g722", "g723_1", "g726", "g726le", "g728", "g729", "gdv", "gem_pipe", "genh",
    "gif", "gif_pipe", "gsm", "gxf", "h261", "h263", "h264", "hca", "hcom", "hdr_pipe", "hevc",
    "hnm", "iamf", "ico", "idcin", "idf", "iff", "ifv", "ilbc", "image2", "image2pipe",
    "ingenient", "ipmovie", "ipu", "ircam", "iss", "iv8", "ivf", "ivr", "j2k_pipe", "jacosub",
    "jpeg_pipe", "jpegls_pipe", "jpegxl_anim", "jpegxl_pipe", "jv", "kux", "kvag", "laf", "lc3",
    "libgme", "libopenmpt", "live_flv", "lmlm4", "loas", "lrc", "luodat", "lvf", "lxf", "m4v",
    "matroska", "mca", "mcc", "mgsts", "microdvd", "mjpeg", "mjpeg_2000", "mlp", "mm", "mmf",
    "mods", "moflex", "mov", "mp3", "mpc", "mpc8", "mpeg", "mpegts", "mpegtsraw", "mpegvideo",
    "mpjpeg", "mpl2", "mpsub", "msf", "msnwctcp", "msp", "mtaf", "mtv", "mulaw", "musx", "mv",
    "mvi", "mxf", "mxg", "nc", "nistsphere", "nsp", "nsv", "nut", "nuv", "obu", "ogg", "oma",
    "osq", "paf", "pam_pipe", "pbm_pipe", "pcx_pipe", "pdv", "pfm_pipe", "pgm_pipe", "pgmyuv_pipe",
    "pgx_pipe", "phm_pipe", "photocd_pipe", "pictor_pipe", "pjs", "pmp", "png_pipe", "pp_bnk",
    "ppm_pipe", "psd_pipe", "psxstr", "pva", "pvf", "qcp", "qdraw_pipe", "qoa", "qoi_pipe", "r3d",
    "rawvideo", "rcwt", "realtext", "redspark", "rka", "rl2", "rm", "roq", "rpl", "rsd", "rso",
    "s16be", "s16le", "s24be", "s24le", "s32be", "s32le", "s337m", "s8", "sami", "sbc", "sbg",
    "scc", "scd", "sdns", "sdr2", "sds", "sdx", "ser", "sga", "sgi_pipe", "shn", "siff",
    "simbiosis_imx", "sln", "smjpeg", "smk", "smush", "sol", "sox", "spdif", "srt", "stl",
    "subviewer", "subviewer1", "sunrast_pipe", "sup", "svag", "svg_pipe", "svs", "swf", "tak",
    "tedcaptions", "thp", "tiertexseq", "tiff_pipe", "tmv", "truehd", "tta", "tty", "txd", "ty",
    "u16be", "u16le", "u24be", "u24le", "u32be", "u32le", "u8", "usm", "v210", "v210x", "vag",
    "vbn_pipe", "vc1", "vc1test", "vidc", "vividas", "vivo", "vmd", "voc", "vpk", "vplayer", "vqf",
    "vvc", "w64", "wady", "wav", "wavarc", "wc3movie", "webm_dash_manifest", "webp_pipe", "webvtt",
    "wsaud", "wsd", "wsvqa", "wtv", "wv", "wve", "xa", "xbin", "xbm_pipe", "xmd", "xmv",
    "xpm_pipe", "xvag", "xwd_pipe", "xwma", "yop", "yuv4mpegpipe",
];

#[cfg(any(test, feature = "test-support"))]
/// The demuxers ffmpeg has that are not in [`DEMUXERS`].
pub const LEFT_OUT: &[&str] = &[
    // Open other files or URLs that the input names, or that its own name
    // leads to (`mlv` opens `<name minus 2 chars>00`..`99`, `vobsub` the
    // `.sub` beside the `.idx`).
    "concat", "hls", "dash", "imf", "mlv", "vobsub", "dvdvideo",
    // Network inputs.
    "rtp", "rtsp", "sdp", "sap",
    // Run scripts (not in the Ubuntu builds; here so a build with them is
    // still sorted).
    "avisynth", "vapoursynth",
    // Devices and generated input, not files. `lavfi`'s movie filter opens
    // any path.
    "alsa", "fbdev", "iec61883", "jack", "kmsgrab", "lavfi", "libcdio", "libdc1394", "openal",
    "oss", "pulse", "video4linux2", "x11grab",
];

/// [`DEMUXERS`] as ffmpeg's `format_whitelist` value.
fn format_whitelist() -> &'static str {
    static JOINED: OnceLock<String> = OnceLock::new();
    JOINED.get_or_init(|| DEMUXERS.join(","))
}

/// The arguments that open the descriptor `fd`, which the converter
/// inherits, as an input: the demuxer list, the `fd` protocol only, then the
/// descriptor. Options for this input (`-ss`, `-hwaccel`) may come before
/// them; ffmpeg gathers input options until the `-i`. The `fd` protocol
/// seeks in a regular file (`pipe:` does not), so a file with its index at
/// the end still opens.
pub fn fd_input_args(fd: RawFd) -> [String; 8] {
    [
        "-format_whitelist".to_string(),
        format_whitelist().to_string(),
        "-protocol_whitelist".to_string(),
        "fd".to_string(),
        "-fd".to_string(),
        fd.to_string(),
        "-i".to_string(),
        "fd:".to_string(),
    ]
}

/// A generated input (`-f lavfi`): for probing what ffmpeg can do, never for
/// a file.
pub fn generated_input_args(graph: &str) -> [&str; 4] {
    ["-f", "lavfi", "-i", graph]
}

/// The output options that write `format` (a conversion's target) to a
/// descriptor. A descriptor has no extension for ffmpeg to pick the muxer
/// by, so it is named: the one ffmpeg picks for a file of that extension,
/// and for a still, `image2pipe` with the encoder `image2` would have
/// picked. `None` for a format with no entry.
pub fn output_format_args(format: &str) -> Option<&'static [&'static str]> {
    Some(match format {
        "mp4" => &["-f", "mp4"],
        "webm" => &["-f", "webm"],
        "gif" => &["-f", "gif"],
        "webp" => &["-f", "webp"],
        "mkv" => &["-f", "matroska"],
        "mp3" => &["-f", "mp3"],
        "m4a" => &["-f", "ipod"],
        "opus" => &["-f", "opus"],
        "wav" => &["-f", "wav"],
        "flac" => &["-f", "flac"],
        "jpg" | "jpeg" => &["-f", "image2pipe", "-c:v", "mjpeg"],
        "png" => &["-f", "image2pipe", "-c:v", "png"],
        _ => return None,
    })
}

/// ffmpeg, through the converter launcher. Each file goes in with
/// [`Converter::ffmpeg_input`], and a file written goes out with
/// [`Converter::ffmpeg_output`] (or to stdout).
pub fn ffmpeg() -> Converter {
    Converter::new("ffmpeg")
}

/// [`ffmpeg`] in `workspace`, for a run that leaves its output there as
/// files (a keyframe pass).
pub fn ffmpeg_in(workspace: &std::sync::Arc<crate::converter::Workspace>) -> Converter {
    Converter::in_workspace("ffmpeg", workspace)
}

/// ffprobe in `workspace` (no network, the workspace's uid), for the caller
/// to add the input to with [`Converter::ffmpeg_input_file`]: a file of that
/// workspace, opened without following links.
pub fn ffprobe_in(workspace: &std::sync::Arc<crate::converter::Workspace>) -> Converter {
    Converter::in_workspace("ffprobe", workspace)
}

/// ffprobe reading `path`, through the converter launcher; the caller adds
/// what to show. ffprobe takes one input, so a second one added later is an
/// error rather than a way around the list.
pub fn ffprobe(path: &Path) -> Converter {
    let mut command = Converter::new("ffprobe");
    command.ffmpeg_input(path);
    command
}

impl Converter {
    /// `path` as the next input: opened here, handed to ffmpeg as a
    /// descriptor, and read through the demuxer list ([`fd_input_args`]).
    pub fn ffmpeg_input(&mut self, path: &Path) -> &mut Self {
        let fd = self.input(path);
        self.args(fd_input_args(fd))
    }

    /// `file`, already open, as the next input: handed to ffmpeg as a
    /// descriptor and read through the demuxer list, as [`ffmpeg_input`] does
    /// a path (for a file of a workspace, opened without following links).
    ///
    /// [`ffmpeg_input`]: Converter::ffmpeg_input
    pub fn ffmpeg_input_file(&mut self, file: std::fs::File) -> &mut Self {
        let fd = self.pass(file);
        self.args(fd_input_args(fd))
    }

    /// `file`, opened here for reading and writing, as the output, written
    /// with the output options `format` (from [`output_format_args`], or a
    /// muxer named the same way).
    pub fn ffmpeg_output(&mut self, file: &std::fs::File, format: &[&str]) -> &mut Self {
        let fd = self.output(file);
        self.args(format).args(["-fd".to_string(), fd.to_string(), "fd:".to_string()])
    }
}

/// Two blobs side by side as in a pool: under one uuid a Matroska with a
/// picture, a sound and a subtitle track, under another a concat list naming
/// it. Returns the pool directory, the blob and the list.
#[cfg(any(test, feature = "test-support"))]
pub fn concat_list_beside_a_blob() -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let pool = std::env::temp_dir().join(format!("rag-ffmpeg-guard-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&pool).unwrap();
    let cues = pool.join("cues.srt");
    std::fs::write(&cues, "1\n00:00:00,000 --> 00:00:01,000\nthe other user's words\n\n").unwrap();
    let blob_uuid = uuid::Uuid::new_v4().to_string();
    let blob = pool.join(&blob_uuid);
    let made = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc=size=64x48:rate=5:duration=1"])
        .args(["-f", "lavfi", "-i", "sine=duration=1"])
        .arg("-i")
        .arg(&cues)
        .args(["-c:v", "mpeg4", "-c:a", "pcm_s16le", "-c:s", "srt", "-f", "matroska"])
        .arg(&blob)
        .status()
        .unwrap();
    assert!(made.success());
    let list = pool.join(uuid::Uuid::new_v4().to_string());
    std::fs::write(&list, format!("ffconcat version 1.0\nfile {blob_uuid}\n")).unwrap();
    (pool, blob, list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn converts_to_wav(command: Converter) -> bool {
        let mut command = command;
        command.args(["-hide_banner", "-loglevel", "error", "-f", "wav", "-"]);
        command
            .run_blocking(std::time::Duration::from_secs(60))
            .is_ok_and(|output| output.status.success() && !output.stdout.is_empty())
    }

    #[test]
    fn a_concat_list_naming_another_blob_is_refused() {
        let (pool, victim, list) = concat_list_beside_a_blob();
        // Without the list the attack works: the fixture is the real thing.
        let bare = std::process::Command::new("ffmpeg")
            .arg("-i")
            .arg(&list)
            .args(["-hide_banner", "-loglevel", "error", "-f", "wav", "-"])
            .output()
            .unwrap();
        assert!(bare.status.success() && !bare.stdout.is_empty(), "a bare -i follows the concat list");

        let mut guarded = ffmpeg();
        guarded.ffmpeg_input(&list);
        assert!(!converts_to_wav(guarded), "the concat list is refused");
        let mut probed = ffprobe(&list);
        probed.args(["-v", "error", "-show_format"]);
        assert!(!probed.run_blocking(std::time::Duration::from_secs(60)).unwrap().status.success(), "ffprobe refuses it too");

        // The blob it named still reads.
        let mut plain = ffmpeg();
        plain.ffmpeg_input(&victim);
        assert!(converts_to_wav(plain));
        let _ = std::fs::remove_dir_all(&pool);
    }

    #[test]
    fn ordinary_media_still_opens() {
        let dir = std::env::temp_dir().join(format!("rag-ffmpeg-plain-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, input: &str, output: &[&str]| -> PathBuf {
            let path = dir.join(name);
            let made = std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", input])
                .args(output)
                .arg(&path)
                .status()
                .unwrap();
            assert!(made.success(), "{name}");
            path
        };
        // Blobs have no extension; ffmpeg goes by the bytes.
        let video = make("video", "testsrc=size=64x48:rate=5:duration=1", &["-c:v", "mpeg4", "-f", "mp4"]);
        let audio = make("audio", "sine=duration=1", &["-c:a", "libmp3lame", "-f", "mp3"]);
        let still = make("still", "color=red:s=16x16", &["-frames:v", "1", "-f", "image2", "-c:v", "png"]);
        // A file with an image extension (an `fs` backend's) may go to
        // image2 or jpeg_pipe, by version; it only has to open.
        let named = make("still.jpg", "color=red:s=16x16", &["-frames:v", "1"]);
        let subtitles = dir.join("cues");
        std::fs::write(&subtitles, "1\n00:00:00,000 --> 00:00:01,000\nhello\n\n").unwrap();
        for (path, format) in [
            (&video, "mov"),
            (&audio, "mp3"),
            (&still, "png_pipe"),
            (&named, "jpeg_pipe"),
            (&subtitles, "srt"),
        ] {
            let mut probe = ffprobe(path);
            probe.args(["-v", "error", "-show_entries", "format=format_name", "-of", "csv=p=0"]);
            let output = probe.run_blocking(std::time::Duration::from_secs(60)).unwrap();
            assert!(output.status.success(), "{}: {}", path.display(), String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains(format), "{}", path.display());
        }
        let mut decode = ffmpeg();
        decode
            .args(["-hide_banner", "-loglevel", "error"])
            .ffmpeg_input(&video)
            .args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"]);
        let decoded = decode.run_blocking(std::time::Duration::from_secs(60)).unwrap();
        assert!(decoded.status.success() && !decoded.stdout.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every conversion target writes through a descriptor root opened, as
    /// the format its extension names, readable afterwards; the muxers that
    /// seek back over what they wrote (mp4's index, the sizes in a WAV or
    /// FLAC header) find a seekable file (security-review-2026-10-06.md
    /// SR-44).
    #[test]
    fn every_conversion_target_is_written_through_a_descriptor() {
        use crate::media_types::{
            CONVERSION_AUDIO_TARGET_FORMATS, CONVERSION_IMAGE_TARGET_FORMATS, CONVERSION_VIDEO_TARGET_FORMATS,
        };
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "rag-ffmpeg-out").unwrap();
        let source = dir.path().join("source");
        let made = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "lavfi", "-i", "testsrc=size=64x48:rate=5:duration=1"])
            .args(["-f", "lavfi", "-i", "sine=duration=1"])
            .args(["-c:v", "mpeg4", "-c:a", "aac", "-f", "mp4"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success());
        let mut formats: Vec<&str> = CONVERSION_AUDIO_TARGET_FORMATS
            .iter()
            .chain(CONVERSION_VIDEO_TARGET_FORMATS)
            .chain(CONVERSION_IMAGE_TARGET_FORMATS)
            .copied()
            .collect();
        formats.sort_unstable();
        formats.dedup();
        for format in formats {
            let args = output_format_args(format).unwrap_or_else(|| panic!("{format} has no output arguments"));
            let target = dir.path().join(format!("out.{format}"));
            let file = crate::converter::create_output(&target).unwrap();
            let mut convert = ffmpeg();
            convert.args(["-hide_banner", "-loglevel", "error", "-nostdin"]).ffmpeg_input(&source);
            if matches!(format, "jpg" | "png" | "webp") {
                convert.args(["-frames:v", "1"]);
            }
            if matches!(format, "mp3" | "wav" | "flac") {
                convert.arg("-vn");
            }
            convert.ffmpeg_output(&file, args);
            let output = convert.run_blocking(std::time::Duration::from_secs(120)).unwrap();
            assert!(output.status.success(), "{format}: {}", String::from_utf8_lossy(&output.stderr));
            let probed = std::process::Command::new("ffprobe")
                .args(["-v", "error", "-show_entries", "format=format_name:format=duration", "-of", "csv=p=0"])
                .arg(&target)
                .output()
                .unwrap();
            let shown = String::from_utf8_lossy(&probed.stdout).to_string();
            assert!(probed.status.success() && !shown.trim().is_empty(), "{format}: {shown}");
            if matches!(format, "mp4" | "wav" | "flac") {
                let duration: f64 = shown.trim().rsplit(',').next().unwrap().parse().unwrap_or(0.0);
                assert!((0.5..2.0).contains(&duration), "{format}: the header was written back ({shown})");
            }
        }
    }

    #[test]
    fn the_list_leaves_out_the_demuxers_that_open_other_files() {
        for name in LEFT_OUT {
            assert!(!DEMUXERS.contains(name), "{name} is both allowed and left out");
        }
        for name in ["concat", "hls", "dash", "imf", "mlv", "vobsub", "lavfi", "sdp", "rtsp"] {
            assert!(LEFT_OUT.contains(&name), "{name}");
        }
        assert!(!format_whitelist().split(',').any(|name| LEFT_OUT.contains(&name)));
    }

    /// Every demuxer the installed ffmpeg has is allowed or left out on
    /// purpose. A newer ffmpeg's demuxer is refused at run time already;
    /// this asks for the decision.
    #[test]
    fn every_installed_demuxer_is_sorted() {
        let output = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-demuxers"])
            .output()
            .unwrap();
        let listing = String::from_utf8_lossy(&output.stdout);
        let mut unsorted = Vec::new();
        // ` D  name  description` (6.x) or ` D d name  description` (8.x,
        // `d` for a device), after a ` --` / ` ---` rule.
        for line in listing.lines().skip_while(|line| !line.trim_start().starts_with("--")).skip(1) {
            let mut fields = line.split_whitespace();
            if fields.next().is_none_or(|flags| !flags.starts_with('D')) {
                continue;
            }
            let Some(mut name) = fields.next() else { continue };
            if name == "d" || name == "E" || name == "Ed" {
                name = fields.next().unwrap_or("");
            }
            let first = name.split(',').next().unwrap_or("");
            if !DEMUXERS.contains(&first) && !LEFT_OUT.contains(&first) {
                unsorted.push(name.to_string());
            }
        }
        assert!(
            unsorted.is_empty(),
            "ffmpeg has demuxers neither allowed nor left out (add each to DEMUXERS or LEFT_OUT): {unsorted:?}"
        );
    }

    /// No other code names ffmpeg or ffprobe, or writes an `-i`: each media
    /// command starts here and each file goes in through `input_args`.
    #[test]
    fn no_media_command_bypasses_the_input_guard() {
        use crate::source_scan::{production_lines, rust_sources};
        // Other tools whose input flag is also `-i`.
        const OTHER_TOOLS: &[(&str, &str)] = &[
            ("src/common/thumbnail.rs", "JxrDecApp"),
            ("src/services/user_jobs/upscale.rs", "realesrgan-ncnn-vulkan"),
        ];
        let mut found = Vec::new();
        for (rel, path) in rust_sources() {
            // The broker names ffmpeg in its list of programs; what it runs
            // was built here, on the client's side (SC-18). Its run has no
            // data directory to read a neighbour's blob from.
            if rel == "core/src/ffmpeg.rs" || rel == "core/src/convert_broker.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let other_tool = OTHER_TOOLS.iter().any(|(file, _)| *file == rel);
            for (n, line) in production_lines(&text) {
                let names_program = line.contains("\"ffmpeg\"") || line.contains("\"ffprobe\"");
                let own_input = line.contains("\"-i\"") && !other_tool;
                if names_program || own_input {
                    found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
            if other_tool && text.contains("ffmpeg::") {
                found.push(format!("{rel}: builds ffmpeg commands beside another tool's -i"));
            }
        }
        assert!(found.is_empty(), "start ffmpeg/ffprobe from common::ffmpeg:\n{}", found.join("\n"));
    }
}
