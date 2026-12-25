//! ATC 4×4 block decoding to RGBA8 for GLES backends without GL_AMD_compressed_ATC_texture.
//! Format identifiers and block sizes follow the Khronos extension. The color palette
//! agrees with AssetStudio's Texture2DDecoderNative/atc.cpp.

#[derive(Clone, Copy)]
enum Alpha {
    Opaque,
    Explicit,
    Interpolated,
}

#[derive(Clone, Copy)]
pub(super) struct Image {
    width: usize,
    height: usize,
    alpha: Alpha,
}

pub(super) fn is_format(format: u32) -> bool {
    matches!(format, 0x8c92 | 0x8c93 | 0x87ee)
}

impl Image {
    pub(super) fn new(format: u32, width: u32, height: u32) -> Option<Self> {
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return None;
        }
        let alpha = match format {
            0x8c92 => Alpha::Opaque,
            0x8c93 => Alpha::Explicit,
            0x87ee => Alpha::Interpolated,
            _ => return None,
        };
        Some(Self { width: width as usize, height: height as usize, alpha })
    }

    fn block_bytes(self) -> usize {
        match self.alpha {
            Alpha::Opaque => 8,
            _ => 16,
        }
    }

    pub(super) fn encoded_len(self) -> usize {
        self.width.div_ceil(4) * self.height.div_ceil(4) * self.block_bytes()
    }

    pub(super) fn decode(self, input: &[u8], rgba: &mut [u8], stride: usize) {
        debug_assert_eq!(input.len(), self.encoded_len());
        debug_assert_eq!(rgba.len(), stride * (self.height - 1) + self.width * 4);
        let columns = self.width.div_ceil(4);
        for (i, block) in input.chunks_exact(self.block_bytes()).enumerate() {
            let color = &block[block.len() - 8..];
            let selectors = u32::from_le_bytes(color[4..8].try_into().unwrap());
            let palette = color_palette(color);
            let alpha = decode_alpha(self.alpha, block);
            let left = i % columns * 4;
            let top = i / columns * 4;
            for y in 0..(self.height - top).min(4) {
                for x in 0..(self.width - left).min(4) {
                    let texel = y * 4 + x;
                    let rgb = palette[((selectors >> (2 * texel)) & 3) as usize];
                    let dst = (top + y) * stride + (left + x) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], alpha[texel]]);
                }
            }
        }
    }
}

fn expand(value: u16, bits: u16) -> u8 {
    ((value << (8 - bits)) | (value >> (2 * bits - 8))) as u8
}

fn color_palette(block: &[u8]) -> [[u8; 3]; 4] {
    let first = u16::from_le_bytes([block[0], block[1]]);
    let second = u16::from_le_bytes([block[2], block[3]]);
    let a = [expand((first >> 10) & 31, 5), expand((first >> 5) & 31, 5), expand(first & 31, 5)];
    let b = [expand(second >> 11, 5), expand((second >> 5) & 63, 6), expand(second & 31, 5)];
    if first & 0x8000 == 0 {
        let blend = |weight: u16| {
            std::array::from_fn(|i| ((weight * u16::from(a[i]) + (8 - weight) * u16::from(b[i])) / 8) as u8)
        };
        [a, blend(5), blend(3), b]
    } else {
        [[0; 3], std::array::from_fn(|i| a[i].saturating_sub(b[i] / 4)), a, b]
    }
}

fn decode_alpha(mode: Alpha, block: &[u8]) -> [u8; 16] {
    match mode {
        Alpha::Opaque => [255; 16],
        Alpha::Explicit => std::array::from_fn(|i| ((block[i / 2] >> (4 * (i % 2))) & 15) * 17),
        Alpha::Interpolated => {
            let a = u16::from(block[0]);
            let b = u16::from(block[1]);
            let mut palette = [block[0], block[1], 0, 0, 0, 0, 0, 255];
            let steps = if a > b { 7 } else { 5 };
            for i in 1..steps {
                palette[(i + 1) as usize] = (((steps - i) * a + i * b) / steps) as u8;
            }
            let bits = u64::from_le_bytes(block[..8].try_into().unwrap()) >> 16;
            std::array::from_fn(|i| palette[((bits >> (3 * i)) & 7) as usize])
        }
    }
}

#[cfg(compat_test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn palette_order_and_partial_blocks() {
        let image = Image::new(0x8c92, 5, 3).unwrap();
        let input = [0x00, 0x7c, 0x1f, 0x00, 0xe4, 0xe4, 0xe4, 0xe4,
                     0x00, 0xfc, 0x1f, 0x00, 0x01, 0x02, 0x03, 0x00];
        let mut output = [0; 60];
        assert_eq!(image.encoded_len(), input.len());
        image.decode(&input, &mut output, 20);
        for (y, row) in output.chunks_exact(20).enumerate() {
            assert_eq!(&row[..16], &[255,0,0,255, 159,0,95,255, 95,0,159,255, 0,0,255,255]);
            assert_eq!(&row[16..], &[[255,0,0,255], [255,0,0,255], [0,0,255,255]][y]);
        }
        let mut shade = [0; 4];
        Image::new(0x8c92, 1, 1).unwrap().decode(&[0x1f,0xfc,0x00,0xf8,1,0,0,0], &mut shade, 4);
        assert_eq!(shade, [192,0,255,255]);
    }

    pub(crate) fn alpha_nibbles_and_both_interpolation_tables() {
        let explicit = [0x10,0x32,0x54,0x76,0x98,0xba,0xdc,0xfe];
        assert_eq!(decode_alpha(Alpha::Explicit, &explicit), std::array::from_fn(|i| (i * 17) as u8));

        for (a,b,expected) in [(210u8,0u8,[210,0,180,150,120,90,60,30]),
                               (10,210,[10,210,50,90,130,170,0,255])] {
            let selectors = (0..16u64).fold(0, |bits,i| bits | ((i % 8) << (16 + 3 * i)));
            let block = (selectors | u64::from(a) | (u64::from(b) << 8)).to_le_bytes();
            assert_eq!(decode_alpha(Alpha::Interpolated, &block), std::array::from_fn(|i| expected[i % 8]));
        }
    }
}
