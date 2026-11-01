// What the upscaler writes is the contract's. Its models are not here: AI-Router
// lists them (`GET /v1/engines`) and the app reads that answer. What stays is
// what the app decides itself: which file kinds it hands to the upscaler (the
// formats table's `upscale_in`).
pub use ai_contract::image_upscale::IMAGE_UPSCALE_OUTPUT_FORMAT;

pub fn is_image_upscale_supported_extension(ext: &str) -> bool {
    crate::media_types::ext_info(ext.trim()).is_some_and(|row| row.upscale_in)
}

/// The extensions the upscaler reads (the rows' `upscale_in`).
pub fn image_upscale_input_extensions() -> impl Iterator<Item = &'static str> {
    crate::media_types::FORMATS.iter().filter(|row| row.upscale_in).map(|row| row.ext)
}
