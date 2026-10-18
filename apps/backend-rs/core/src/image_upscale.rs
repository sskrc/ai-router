use serde::Serialize;

pub const IMAGE_UPSCALE_OUTPUT_FORMAT: &str = "png";

/// Where the setup puts realesrgan-ncnn-vulkan, its models in `models/`
/// beside it: outside the data directory, where only root may write
/// (security-review-fixes-2026-10-06.md SR-43). The setup writes it to
/// `AI_IMAGE_UPSCALE_BINARY`; this is the same default for a run without it.
pub const DEFAULT_BINARY: &str = "/usr/local/lib/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan";

/// realesrgan-ncnn-vulkan's path.
pub fn binary_path() -> String {
    crate::env::env_optional_string("AI_IMAGE_UPSCALE_BINARY").unwrap_or_else(|| DEFAULT_BINARY.to_string())
}

/// Whether realesrgan-ncnn-vulkan is installed. The setup installs it only
/// on the machines its release has a build for (x86_64): elsewhere upscaling
/// is not offered, rather than offered and failing at every start
/// (architecture-review-support-table-2026-10-19.md).
pub fn installed() -> bool {
    std::path::Path::new(&binary_path()).is_file()
}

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

pub fn is_image_upscale_supported_extension(ext: &str) -> bool {
    crate::media_types::ext_info(ext.trim()).is_some_and(|row| row.upscale_in)
}

/// The extensions the upscaler reads (the rows' `upscale_in`).
pub fn image_upscale_input_extensions() -> impl Iterator<Item = &'static str> {
    crate::media_types::FORMATS.iter().filter(|row| row.upscale_in).map(|row| row.ext)
}

pub fn image_upscale_model_spec(model_id: &str) -> Option<&'static ImageUpscaleModelSpec> {
    let normalized = model_id.trim();
    if normalized.is_empty() {
        return None;
    }
    IMAGE_UPSCALE_MODELS
        .iter()
        .find(|spec| spec.id == normalized)
}

pub fn image_upscale_native_model_name(model_id: &str) -> Option<&'static str> {
    image_upscale_model_spec(model_id).map(|spec| spec.native_model_name)
}

pub fn default_image_upscale_model_id() -> &'static str {
    if let Some(value) = crate::env::env_optional_string("AI_IMAGE_UPSCALE_MODEL_ID") {
        if let Some(spec) = image_upscale_model_spec(&value) {
            return spec.id;
        }
    }

    IMAGE_UPSCALE_MODELS
        .first()
        .map(|spec| spec.id)
        .unwrap_or("caidas/swin2SR-lightweight-x2-64")
}

pub fn image_upscale_model_catalog() -> String {
    IMAGE_UPSCALE_MODELS
        .iter()
        .map(|spec| format!("{} ({} / {}x)", spec.id, spec.label, spec.scale))
        .collect::<Vec<_>>()
        .join(", ")
}
