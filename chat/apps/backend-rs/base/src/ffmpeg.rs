//! How ffmpeg reads a file and writes a conversion (security-review-2026-10-06.md
//! SR-5, SR-44).
//!
//! Given a bare path, ffmpeg picks the demuxer from the file's bytes, and a
//! few demuxers go on to open files the input names. A file that began
//! `ffconcat version 1.0` and listed another file's name made the concat
//! demuxer read that file from the same directory, and converting it handed
//! back someone else's video. So every file ffmpeg reads goes in through
//! [`Converter::ffmpeg_input`]: the demuxer must be one of [`DEMUXERS`], and the
//! input opens through the `fd` protocol only, as a descriptor this process
//! opened. ffmpeg runs as a converter (`crate::converter`), which cannot open a
//! file of the chat's by its path. What it writes goes out through a
//! descriptor too ([`Converter::ffmpeg_output`]), by the muxer of the format's
//! row in [`CONVERSIONS`].
//!
//! The chat server starts ffmpeg in one place, through this guard (its own
//! `guards::ffmpeg_starts_in_one_place_through_the_input_guard`); no code of
//! this crate names ffmpeg or writes an `-i` but this file (`guards.rs`).
//!
//! (The copy's source is `core/src/ffmpeg.rs` of AI-Router's `ai-router-core`:
//! the demuxers, the input's arguments and the muxers of `output_format_args`,
//! which [`CONVERSIONS`] is a copy of (repo-split-2026-11-02.md, "ずれの恐れが
//! ある写し"). Its builders of the programs, its ffprobe and its generated
//! inputs did not come: the chat probes nothing.)

use crate::converter::Converter;
use std::os::fd::RawFd;
use std::path::Path;
use std::sync::OnceLock;

/// The demuxers ffmpeg may pick for a file we hand it: every demuxer of the
/// ffmpeg builds we run (6.1 on the CI runner, 8.0 in the dev containers),
/// but those in `LEFT_OUT`. A demuxer missing from both lists (a newer
/// ffmpeg's) is refused until someone looks at it;
/// `every_installed_demuxer_is_sorted` names it.
///
/// Each entry is a demuxer's first name: ffmpeg matches `mov` against
/// `mov,mp4,m4a,3gp,3g2,mj2`.
///
/// `image2` stays. It reads a sequence only when the file name holds a
/// `%d`, and only next to the input; the chat hands ffmpeg a descriptor, which
/// has no name. `mov` stays too: it follows a file's data references only with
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

/// The demuxers ffmpeg has that are not in [`DEMUXERS`].
#[cfg(test)]
const LEFT_OUT: &[&str] = &[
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
/// descriptor. Options for this input (`-ss`) may come before them; ffmpeg
/// gathers input options until the `-i`. The `fd` protocol seeks in a regular
/// file (`pipe:` does not), so a file with its index at the end still opens.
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

/// What a conversion makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Video,
    Audio,
    Image,
}

/// A format a conversion makes: its name (the tool's `format`, the file's
/// extension), what it is, its type, and the output options ffmpeg writes it
/// to a descriptor with. A descriptor has no extension for ffmpeg to pick the
/// muxer by, so it is named: the one ffmpeg picks for a file of that
/// extension, and for a still, `image2pipe` with the encoder `image2` would
/// have picked.
#[derive(Clone, Copy, Debug)]
pub struct Conversion {
    pub name: &'static str,
    pub made: Made,
    pub mime: &'static str,
    pub muxer: &'static [&'static str],
}

/// The formats a conversion makes, the one table of them (the server's tool
/// reads its names, its types and its muxers here). The muxers are a copy of
/// `output_format_args` of AI-Router's `core/src/ffmpeg.rs`, whose test
/// `every_conversion_target_is_written_through_a_descriptor` is this file's too
/// (repo-split-2026-11-02.md, "ずれの恐れがある写し"): a muxer changed in one
/// is to be looked at in the other.
pub const CONVERSIONS: [Conversion; 12] = [
    Conversion { name: "mp4", made: Made::Video, mime: "video/mp4", muxer: &["-f", "mp4"] },
    Conversion { name: "webm", made: Made::Video, mime: "video/webm", muxer: &["-f", "webm"] },
    Conversion { name: "mkv", made: Made::Video, mime: "video/x-matroska", muxer: &["-f", "matroska"] },
    Conversion { name: "gif", made: Made::Image, mime: "image/gif", muxer: &["-f", "gif"] },
    Conversion { name: "webp", made: Made::Image, mime: "image/webp", muxer: &["-f", "webp"] },
    Conversion { name: "jpg", made: Made::Image, mime: "image/jpeg", muxer: &["-f", "image2pipe", "-c:v", "mjpeg"] },
    Conversion { name: "png", made: Made::Image, mime: "image/png", muxer: &["-f", "image2pipe", "-c:v", "png"] },
    Conversion { name: "mp3", made: Made::Audio, mime: "audio/mpeg", muxer: &["-f", "mp3"] },
    Conversion { name: "m4a", made: Made::Audio, mime: "audio/mp4", muxer: &["-f", "ipod"] },
    Conversion { name: "opus", made: Made::Audio, mime: "audio/ogg", muxer: &["-f", "opus"] },
    Conversion { name: "wav", made: Made::Audio, mime: "audio/wav", muxer: &["-f", "wav"] },
    Conversion { name: "flac", made: Made::Audio, mime: "audio/flac", muxer: &["-f", "flac"] },
];

/// The row of the format `name` (`mp4`, `flac`), if a conversion makes it.
pub fn conversion(name: &str) -> Option<&'static Conversion> {
    CONVERSIONS.iter().find(|conversion| conversion.name == name)
}

impl Converter {
    /// `path` as the next input: opened here, handed to ffmpeg as a
    /// descriptor, and read through the demuxer list ([`fd_input_args`]).
    pub fn ffmpeg_input(&mut self, path: &Path) -> &mut Self {
        let fd = self.input(path);
        self.args(fd_input_args(fd))
    }

    /// `file`, opened here for reading and writing, as the output, written
    /// with the output options `format` (a row's `muxer` of [`CONVERSIONS`],
    /// or a muxer named the same way).
    pub fn ffmpeg_output(&mut self, file: &std::fs::File, format: &[&str]) -> &mut Self {
        let fd = self.output(file);
        self.args(format).args(["-fd".to_string(), fd.to_string(), "fd:".to_string()])
    }
}

/// Two files side by side as in a store: under one random name a Matroska with
/// a picture, a sound and a subtitle track, under another a concat list naming
/// it. Returns the directory, the file and the list.
#[cfg(any(test, feature = "test-support"))]
pub fn concat_list_beside_a_blob() -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let pool = std::env::temp_dir().join(format!("ai-chat-ffmpeg-guard-{}", uuid::Uuid::new_v4()));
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

    /// Whether the host has ffmpeg and ffprobe (the tests that run them say so
    /// when it has not).
    fn has_ffmpeg() -> bool {
        let found = ["ffmpeg", "ffprobe"].iter().all(|program| std::process::Command::new(program).arg("-version").output().is_ok_and(|output| output.status.success()));
        if !found {
            crate::converter::skipped("ffmpeg or ffprobe is not on this host");
        }
        found
    }

    /// ffmpeg reading `path` through the input guard (as the server's
    /// `run_ffmpeg` does), and ffprobe the same way.
    fn ffmpeg_reading(path: &std::path::Path) -> Converter {
        let mut command = Converter::new("ffmpeg");
        command.ffmpeg_input(path);
        command
    }

    fn ffprobe_reading(path: &std::path::Path) -> Converter {
        let mut command = Converter::new("ffprobe");
        command.ffmpeg_input(path);
        command
    }

    fn converts_to_wav(command: Converter) -> bool {
        let mut command = command;
        command.args(["-hide_banner", "-loglevel", "error", "-f", "wav", "-"]);
        command
            .run_blocking(std::time::Duration::from_secs(60))
            .is_ok_and(|output| output.status.success() && !output.stdout.is_empty())
    }

    #[test]
    fn a_concat_list_naming_another_blob_is_refused() {
        if !has_ffmpeg() {
            return;
        }
        let (pool, victim, list) = concat_list_beside_a_blob();
        // Without the list the attack works: the fixture is the real thing.
        let bare = std::process::Command::new("ffmpeg")
            .arg("-i")
            .arg(&list)
            .args(["-hide_banner", "-loglevel", "error", "-f", "wav", "-"])
            .output()
            .unwrap();
        assert!(bare.status.success() && !bare.stdout.is_empty(), "a bare -i follows the concat list");

        assert!(!converts_to_wav(ffmpeg_reading(&list)), "the concat list is refused");
        let mut probed = ffprobe_reading(&list);
        probed.args(["-v", "error", "-show_format"]);
        assert!(!probed.run_blocking(std::time::Duration::from_secs(60)).unwrap().status.success(), "ffprobe refuses it too");

        // The blob it named still reads.
        assert!(converts_to_wav(ffmpeg_reading(&victim)));
        let _ = std::fs::remove_dir_all(&pool);
    }

    #[test]
    fn ordinary_media_still_opens() {
        if !has_ffmpeg() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("ai-chat-ffmpeg-plain-{}", uuid::Uuid::new_v4()));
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
        // The chat's files have no extension; ffmpeg goes by the bytes.
        let video = make("video", "testsrc=size=64x48:rate=5:duration=1", &["-c:v", "mpeg4", "-f", "mp4"]);
        let audio = make("audio", "sine=duration=1", &["-c:a", "libmp3lame", "-f", "mp3"]);
        let still = make("still", "color=red:s=16x16", &["-frames:v", "1", "-f", "image2", "-c:v", "png"]);
        // A file with an image extension may go to image2 or jpeg_pipe, by
        // version; it only has to open.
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
            let mut probe = ffprobe_reading(path);
            probe.args(["-v", "error", "-show_entries", "format=format_name", "-of", "csv=p=0"]);
            let output = probe.run_blocking(std::time::Duration::from_secs(60)).unwrap();
            assert!(output.status.success(), "{}: {}", path.display(), String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains(format), "{}", path.display());
        }
        let mut decode = Converter::new("ffmpeg");
        decode
            .args(["-hide_banner", "-loglevel", "error"])
            .ffmpeg_input(&video)
            .args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"]);
        let decoded = decode.run_blocking(std::time::Duration::from_secs(60)).unwrap();
        assert!(decoded.status.success() && !decoded.stdout.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every conversion target writes through a descriptor root opened, as
    /// the format its row names, readable afterwards; the muxers that seek
    /// back over what they wrote (mp4's index, the sizes in a WAV or FLAC
    /// header) find a seekable file (security-review-2026-10-06.md SR-44).
    /// The same test is AI-Router's, over the formats of its
    /// `output_format_args`; here, over every row of [`CONVERSIONS`].
    #[test]
    fn every_conversion_target_is_written_through_a_descriptor() {
        if !has_ffmpeg() {
            return;
        }
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-ffmpeg-out").unwrap();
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
        for Conversion { name, made, muxer, .. } in CONVERSIONS {
            let target = dir.path().join(format!("out.{name}"));
            let file = crate::converter::create_output(&target).unwrap();
            let mut convert = Converter::new("ffmpeg");
            convert.args(["-hide_banner", "-loglevel", "error", "-nostdin"]).ffmpeg_input(&source);
            match made {
                Made::Image => convert.args(["-frames:v", "1", "-an"]),
                Made::Audio => convert.arg("-vn"),
                Made::Video => &mut convert,
            };
            convert.ffmpeg_output(&file, muxer);
            let output = convert.run_blocking(std::time::Duration::from_secs(120)).unwrap();
            assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
            let probed = std::process::Command::new("ffprobe")
                .args(["-v", "error", "-show_entries", "format=format_name:format=duration", "-of", "csv=p=0"])
                .arg(&target)
                .output()
                .unwrap();
            let shown = String::from_utf8_lossy(&probed.stdout).to_string();
            assert!(probed.status.success() && !shown.trim().is_empty(), "{name}: {shown}");
            if matches!(name, "mp4" | "wav" | "flac") {
                let duration: f64 = shown.trim().rsplit(',').next().unwrap().parse().unwrap_or(0.0);
                assert!((0.5..2.0).contains(&duration), "{name}: the header was written back ({shown})");
            }
        }
    }

    /// The table: one row a name, a type of what it says it makes, a muxer
    /// named for a descriptor, and the twelve formats the tool offers.
    #[test]
    fn the_table_of_conversions_is_one_row_a_format() {
        let names: Vec<&str> = CONVERSIONS.iter().map(|conversion| conversion.name).collect();
        assert_eq!(names, ["mp4", "webm", "mkv", "gif", "webp", "jpg", "png", "mp3", "m4a", "opus", "wav", "flac"]);
        for row in CONVERSIONS {
            assert_eq!(conversion(row.name).map(|found| found.name), Some(row.name));
            let kind = match row.made {
                Made::Video => "video/",
                Made::Audio => "audio/",
                Made::Image => "image/",
            };
            assert!(row.mime.starts_with(kind), "{}: {}", row.name, row.mime);
            assert_eq!(row.muxer.first(), Some(&"-f"), "{}: the muxer is named", row.name);
        }
        assert!(conversion("jpeg").is_none() && conversion("MP4").is_none() && conversion("").is_none());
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
        let args = fd_input_args(7);
        assert_eq!(args[2..], ["-protocol_whitelist", "fd", "-fd", "7", "-i", "fd:"].map(String::from));
        assert_eq!(args[..1], ["-format_whitelist".to_string()]);
    }

    /// Every demuxer the installed ffmpeg has is allowed or left out on
    /// purpose. A newer ffmpeg's demuxer is refused at run time already;
    /// this asks for the decision.
    #[test]
    fn every_installed_demuxer_is_sorted() {
        if !has_ffmpeg() {
            return;
        }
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
}
