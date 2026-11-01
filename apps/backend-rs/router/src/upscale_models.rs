//! The models the upscaler lists, and where the setup puts its program.
//!
//! What a caller is told of them is the router's answer (`GET /v1/engines`,
//! `engine_info`: the id, the scale, a label and a line); what stays here is
//! how the router runs one (`native_model_name`, the name realesrgan-ncnn-vulkan
//! knows it by). The app reads the answer and never this table.

/// Where the setup puts realesrgan-ncnn-vulkan, its models in `models/` beside
/// it: outside the data directory, where only root may write
/// (security-review-fixes-2026-10-06.md SR-43). The setup writes it to
/// `[upscale].binary`; this is the same default for a run without it.
pub const DEFAULT_BINARY: &str = "/usr/local/lib/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan";

#[derive(Debug, Clone, Copy)]
pub struct ImageUpscaleModelSpec {
    pub id: &'static str,
    pub scale: u32,
    pub label: &'static str,
    pub description: &'static str,
    pub native_model_name: &'static str,
}

pub const IMAGE_UPSCALE_MODELS: &[ImageUpscaleModelSpec] = &[
    ImageUpscaleModelSpec {
        id: "caidas/swin2SR-lightweight-x2-64",
        scale: 2,
        label: "Lightweight x2",
        description: "Fast and low-memory 2x super-resolution for everyday images.",
        native_model_name: "realesr-animevideov3",
    },
    ImageUpscaleModelSpec {
        id: "caidas/swin2SR-classical-sr-x2-64",
        scale: 2,
        label: "Classical x2",
        description: "Balanced 2x super-resolution for general still images.",
        native_model_name: "realesrgan-x4plus",
    },
    ImageUpscaleModelSpec {
        id: "caidas/swin2SR-classical-sr-x4-64",
        scale: 4,
        label: "Classical x4",
        description: "Balanced 4x super-resolution for general still images.",
        native_model_name: "realesrgan-x4plus",
    },
    ImageUpscaleModelSpec {
        id: "caidas/swin2SR-compressed-sr-x4-48",
        scale: 4,
        label: "Compressed x4",
        description: "Sharper 4x upscaling for compressed sources.",
        native_model_name: "realesrgan-x4plus",
    },
    ImageUpscaleModelSpec {
        id: "caidas/swin2SR-realworld-sr-x4-64-bsrgan-psnr",
        scale: 4,
        label: "Realworld x4",
        description: "Robust 4x enhancement for mixed real-world photos.",
        native_model_name: "realesrgan-x4plus",
    },
    ImageUpscaleModelSpec {
        id: "xinntao/RealESRGAN_x4plus_anime_6B",
        scale: 4,
        label: "Anime x4",
        description: "Anime-focused 4x super-resolution.",
        native_model_name: "realesrgan-x4plus-anime",
    },
];
