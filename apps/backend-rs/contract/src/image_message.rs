//! An image in a message, as the OpenAI shape has it.

use serde_json::{json, Value};

/// `data:` URL for an inline image content part.
pub fn data_url(mime: &str, base64: &str) -> String {
    let mime = mime.trim();
    let mime = if mime.is_empty() || !mime.starts_with("image/") || mime.ends_with('*') {
        guess_image_mime(base64)
    } else {
        mime
    };
    format!("data:{mime};base64,{base64}")
}

pub fn image_part(mime: &str, base64: &str) -> Value {
    json!({
        "type": "image_url",
        "image_url": { "url": data_url(mime, base64) }
    })
}

/// The image format from the first bytes, read off the base64 prefix so the
/// payload is never decoded. Ollama messages carry bare base64 with no MIME
/// type; OpenAI content parts need one. JPEG is the fallback because the
/// photo library is overwhelmingly JPEG.
pub fn guess_image_mime(base64: &str) -> &'static str {
    let head = base64.trim_start();
    if head.starts_with("/9j/") {
        "image/jpeg"
    } else if head.starts_with("iVBORw0KGgo") {
        "image/png"
    } else if head.starts_with("R0lGOD") {
        "image/gif"
    } else if head.starts_with("UklGR") {
        "image/webp"
    } else if head.starts_with("Qk") {
        "image/bmp"
    } else if head.starts_with("SUkq") || head.starts_with("TU0A") {
        "image/tiff"
    } else {
        "image/jpeg"
    }
}
