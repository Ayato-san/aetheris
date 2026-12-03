//! Lossless cooked-texture encoding. Cropped UI sprites keep their own encoder.
use image::{
    ImageEncoder,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use std::io;

pub(super) const COMPRESSION: CompressionType = CompressionType::Level(3);
pub(super) const FILTER: FilterType = FilterType::Paeth;

pub(super) fn encode(rgba: &[u8], width: u32, height: u32) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, COMPRESSION, FILTER)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .map_err(io::Error::other)?;
    Ok(bytes)
}

pub(super) fn record_policy(control: &mut crate::game_data::reader::Control<'_>) {
    control.metrics(
        "images.png_encoding",
        serde_json::json!({
            "compression": "deflate_level_3", "filter": "paeth", "lossless": true,
            "sprite_encoder": "unchanged", "per_png_limit_bytes": 16 * 1024 * 1024,
            "per_extraction_limit_bytes": 1024 * 1024 * 1024
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encoding_preserves_dimensions_rgb_and_every_alpha_value() {
        let rgba: Vec<u8> = (0..256)
            .flat_map(|i| [i as u8, (255 - i) as u8, (i / 2) as u8, i as u8])
            .collect();
        let bytes = encode(&rgba, 16, 16).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(decoded.dimensions(), (16, 16));
        assert_eq!(decoded.as_raw(), &rgba);
        assert_eq!(encode(&rgba, 16, 16).unwrap(), bytes);
    }
}
