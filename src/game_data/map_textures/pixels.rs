use crate::game_data::binary::invalid;
use std::io;

/// Decode the non-virtual PC formats used by the client's UI and map textures.
/// RGBA remains unpremultiplied, including BC1's transparent fourth colour.
pub(super) fn decode(
    format: &str,
    width: usize,
    height: usize,
    data: &[u8],
) -> io::Result<Vec<u8>> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(invalid("map dimensions exceed limits"));
    }
    if matches!(format, "PF_BC4" | "PF_BC5" | "PF_BC7") {
        return decode_bc(format, width, height, data);
    }
    if format == "PF_G8" {
        if data.len() != width * height {
            return Err(invalid("invalid gray payload length"));
        }
        return Ok(data.iter().flat_map(|&v| [v, v, v, 255]).collect());
    }
    if format == "PF_R8G8B8A8" {
        if data.len() != width * height * 4 {
            return Err(invalid("invalid RGBA payload length"));
        }
        return Ok(data.to_vec());
    }
    if format == "PF_B8G8R8A8" {
        if data.len() != width * height * 4 {
            return Err(invalid("invalid BGRA payload length"));
        }
        let mut result = data.to_vec();
        for pixel in result.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        return Ok(result);
    }
    let stride = match format {
        "PF_DXT1" => 8,
        "PF_DXT3" | "PF_DXT5" => 16,
        _ => return Err(invalid(format!("unsupported map pixel format {format}"))),
    };
    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);
    if data.len() != blocks_x * blocks_y * stride {
        return Err(invalid("invalid BC payload length"));
    }
    let mut output = vec![0; width * height * 4];
    for (block_index, block) in data.chunks_exact(stride).enumerate() {
        let color = &block[stride - 8..];
        let c0 = u16::from_le_bytes(color[..2].try_into().unwrap());
        let c1 = u16::from_le_bytes(color[2..4].try_into().unwrap());
        let rgb = |c: u16| {
            let r = (c >> 11) & 31;
            let g = (c >> 5) & 63;
            let b = c & 31;
            [
                (r << 3 | r >> 2) as u8,
                (g << 2 | g >> 4) as u8,
                (b << 3 | b >> 2) as u8,
                255,
            ]
        };
        let mut colors = [rgb(c0), rgb(c1), [0, 0, 0, 255], [0; 4]];
        let first = colors[0];
        let second = colors[1];
        if stride == 16 || c0 > c1 {
            for (i, _) in first[..3].iter().enumerate() {
                colors[2][i] = ((2 * u16::from(first[i]) + u16::from(second[i])) / 3) as u8;
                colors[3][i] = ((u16::from(first[i]) + 2 * u16::from(second[i])) / 3) as u8;
            }
            colors[3][3] = 255;
        } else {
            for (i, _) in first[..3].iter().enumerate() {
                colors[2][i] = ((u16::from(first[i]) + u16::from(second[i])) / 2) as u8;
            }
        }
        let mut alpha = [255u8; 8];
        let mut alpha_indices = 0u64;
        if format == "PF_DXT5" {
            alpha[0] = block[0];
            alpha[1] = block[1];
            if alpha[0] > alpha[1] {
                for i in 1..=6 {
                    alpha[i + 1] =
                        (((7 - i) * usize::from(alpha[0]) + i * usize::from(alpha[1]) + 3) / 7)
                            as u8;
                }
            } else {
                for i in 1..=4 {
                    alpha[i + 1] =
                        (((5 - i) * usize::from(alpha[0]) + i * usize::from(alpha[1]) + 2) / 5)
                            as u8;
                }
                alpha[6] = 0;
                alpha[7] = 255;
            }
            for (i, b) in block[2..8].iter().enumerate() {
                alpha_indices |= u64::from(*b) << (i * 8);
            }
        }
        let indices = u32::from_le_bytes(color[4..8].try_into().unwrap());
        for pixel in 0..16 {
            let x = block_index % blocks_x * 4 + pixel % 4;
            let y = block_index / blocks_x * 4 + pixel / 4;
            if x >= width || y >= height {
                continue;
            }
            let mut rgba = colors[((indices >> (pixel * 2)) & 3) as usize];
            if format == "PF_DXT5" {
                rgba[3] = alpha[((alpha_indices >> (pixel * 3)) & 7) as usize];
            } else if format == "PF_DXT3" {
                rgba[3] = ((block[pixel / 2] >> (pixel % 2 * 4)) & 15) * 17;
            }
            output[(y * width + x) * 4..(y * width + x + 1) * 4].copy_from_slice(&rgba);
        }
    }
    Ok(output)
}

fn decode_bc(format: &str, width: usize, height: usize, data: &[u8]) -> io::Result<Vec<u8>> {
    let stride = if format == "PF_BC4" { 8 } else { 16 };
    let columns = width.div_ceil(4);
    if data.len() != columns * height.div_ceil(4) * stride {
        return Err(invalid("invalid compressed icon payload length"));
    }
    let mut result = vec![0; width * height * 4];
    for (index, compressed) in data.chunks_exact(stride).enumerate() {
        let mut block = [0; 64];
        match format {
            "PF_BC7" => bcdec_rs::bc7(compressed, &mut block, 16),
            "PF_BC4" => {
                let mut gray = [0; 16];
                bcdec_rs::bc4(compressed, &mut gray, 4, false);
                for (p, value) in block.as_chunks_mut::<4>().0.iter_mut().zip(gray) {
                    p.copy_from_slice(&[value, value, value, 255]);
                }
            }
            "PF_BC5" => {
                let mut rg = [0; 32];
                bcdec_rs::bc5(compressed, &mut rg, 8, false);
                for (p, values) in block
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(rg.as_chunks::<2>().0)
                {
                    let x = i32::from(values[0]);
                    let y = i32::from(values[1]);
                    let z = 4 * (y * (255 - y) + x * (255 - x)) - 65025;
                    let blue = if z <= 0 {
                        128
                    } else {
                        let root = ((f64::from(z) * 16130.0 + 9999.0).sqrt()) as i32;
                        (((root * 257) >> 16) + 128) as u8
                    };
                    p.copy_from_slice(&[values[0], values[1], blue, 255]);
                }
            }
            _ => return Err(invalid("unsupported compressed icon format")),
        }
        for (i, pixel) in block.as_chunks::<4>().0.iter().enumerate() {
            let x = index % columns * 4 + i % 4;
            let y = index / columns * 4 + i / 4;
            if x < width && y < height {
                result[(y * width + x) * 4..(y * width + x + 1) * 4].copy_from_slice(pixel);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bc7_blocks_are_bounded_and_bc4_is_grayscale() {
        assert_eq!(decode("PF_BC7", 1, 1, &[0; 16]).unwrap(), [0; 4]);
        assert!(decode("PF_BC7", 5, 1, &[0; 16]).is_err());
        let block = [42, 42, 0, 0, 0, 0, 0, 0];
        assert_eq!(decode("PF_BC4", 1, 1, &block).unwrap(), [42, 42, 42, 255]);
    }
    #[test]
    fn icon_rgba_gray_and_explicit_bc2_alpha() {
        assert_eq!(decode("PF_G8", 1, 1, &[42]).unwrap(), [42, 42, 42, 255]);
        assert_eq!(
            decode("PF_R8G8B8A8", 1, 1, &[1, 2, 3, 4]).unwrap(),
            [1, 2, 3, 4]
        );
        let mut block = [0; 16];
        block[0] = 0x8f;
        block[8..10].copy_from_slice(&0xf800u16.to_le_bytes());
        let pixels = decode("PF_DXT3", 2, 1, &block).unwrap();
        assert_eq!(pixels, [255, 0, 0, 255, 255, 0, 0, 136]);
    }
    #[test]
    fn bc1_transparency_and_clipped_blocks() {
        let block = [0, 0, 255, 255, 255, 255, 255, 255];
        assert_eq!(decode("PF_DXT1", 1, 2, &block).unwrap(), vec![0; 8]);
        assert!(decode("PF_DXT1", 5, 4, &block).is_err());
        assert!(decode("PF_DXT1", 4097, 1, &[]).is_err());
    }
    #[test]
    fn bc3_interpolated_alpha_and_bgra_channels() {
        let block = [255, 0, 2, 0, 0, 0, 0, 0, 0, 248, 0, 0, 0, 0, 0, 0];
        let data = decode("PF_DXT5", 4, 4, &block).unwrap();
        assert_eq!(&data[..4], &[255, 0, 0, 219]);
        assert_eq!(
            decode("PF_B8G8R8A8", 1, 1, &[1, 2, 3, 4]).unwrap(),
            [3, 2, 1, 4]
        );
    }
}
