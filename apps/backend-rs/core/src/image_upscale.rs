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

// What the upscaler has is the contract's (AI-Router lists it); where its
// program is, which file kinds it reads and the default model are this
// crate's (the router's machine, the formats table, the environment).
pub use ai_contract::image_upscale::{
    image_upscale_model_catalog, image_upscale_model_spec, ImageUpscaleModelSpec, IMAGE_UPSCALE_MODELS, IMAGE_UPSCALE_OUTPUT_FORMAT,
};

pub fn is_image_upscale_supported_extension(ext: &str) -> bool {
    crate::media_types::ext_info(ext.trim()).is_some_and(|row| row.upscale_in)
}

/// The extensions the upscaler reads (the rows' `upscale_in`).
pub fn image_upscale_input_extensions() -> impl Iterator<Item = &'static str> {
    crate::media_types::FORMATS.iter().filter(|row| row.upscale_in).map(|row| row.ext)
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
