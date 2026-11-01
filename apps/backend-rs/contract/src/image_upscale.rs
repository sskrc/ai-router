//! The models the image upscaler has, as AI-Router lists them, and the format
//! it writes: what a job of the app names and what the chat is told.

use serde::Serialize;

pub const IMAGE_UPSCALE_OUTPUT_FORMAT: &str = "png";

#[derive(Debug, Clone, Copy, Serialize)]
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

pub fn image_upscale_model_spec(model_id: &str) -> Option<&'static ImageUpscaleModelSpec> {
    let normalized = model_id.trim();
    if normalized.is_empty() {
        return None;
    }
    IMAGE_UPSCALE_MODELS
        .iter()
        .find(|spec| spec.id == normalized)
}

pub fn image_upscale_model_catalog() -> String {
    IMAGE_UPSCALE_MODELS
        .iter()
        .map(|spec| format!("{} ({} / {}x)", spec.id, spec.label, spec.scale))
        .collect::<Vec<_>>()
        .join(", ")
}
