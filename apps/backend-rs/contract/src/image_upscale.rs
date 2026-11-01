//! What the image upscaler writes. Its models and its bounds are what the
//! router says (`GET /v1/engines`, `upscale`); the file kind of the result is
//! fixed, so the app names its output file by it.

pub const IMAGE_UPSCALE_OUTPUT_FORMAT: &str = "png";
