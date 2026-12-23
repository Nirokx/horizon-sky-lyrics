//! What the letters' shader (`shaders/pipeline/letters.wgsl`) reads: the glyph
//! atlas and one record per letter, as buffers of floats. Texels are kept as
//! whole numbers three to a float, which every float holds exactly, so no
//! driver can change them on the way.

use crate::atlas::{Atlas, MAX_SIDE};
use crate::scene::Quad;

/// Bytes of the atlas buffer, enough for the widest atlas.
pub const FIELD_BYTES: u32 = (MAX_SIDE * MAX_SIDE / 3) * 4;
/// The most letters drawn at once, shadows included.
pub const MAX_LETTERS: usize = 4096;
const HEADER_BYTES: usize = 16;
const LETTER_BYTES: usize = 80;
/// Bytes of the letter buffer.
pub const LETTERS_BYTES: u32 = (HEADER_BYTES + MAX_LETTERS * LETTER_BYTES) as u32;
/// Letters to a row of the grid their texture coordinates are spread over.
const COLUMNS: usize = 64;

fn put(out: &mut Vec<u8>, values: [f32; 4]) {
    for value in values {
        out.extend_from_slice(&value.to_ne_bytes());
    }
}

/// The atlas's texels, row by row, for the shader's `field`.
pub fn pack_field(atlas: &Atlas) -> Vec<u8> {
    let floats = atlas.pixels.len().div_ceil(3).next_multiple_of(4);
    let mut out = Vec::with_capacity(floats * 4);
    for texels in atlas.pixels.chunks(3) {
        let whole = texels.iter().rev().fold(0u32, |sum, &t| sum << 8 | u32::from(t));
        out.extend_from_slice(&(whole as f32).to_ne_bytes());
    }
    out.resize(floats * 4, 0);
    out
}

/// The letters' records after a header with the atlas's side, for the shader's `letters`.
pub fn pack_letters(out: &mut Vec<u8>, quads: &[Quad], side: u32) {
    out.clear();
    out.reserve(HEADER_BYTES + quads.len() * LETTER_BYTES);
    let side = side as f32;
    put(out, [side, 0.0, 0.0, 0.0]);
    for quad in quads {
        let [u0, v0, u1, v1] = quad.uv;
        put(out, [u0 * side, v0 * side, (u1 - u0) * side, (v1 - v0) * side].map(f32::round));
        for colour in [quad.fill, quad.line, quad.glow] {
            put(out, colour.map(|c| f32::from(c) / 255.0));
        }
        put(out, quad.params);
    }
}

/// The texture coordinates of letter `index`'s corners, as the quads give theirs:
/// top left, top right, bottom right, bottom left. Each letter has a cell of the
/// grid to itself with a margin round it, so the shader can tell which it is on.
pub fn corner_uvs(index: usize) -> [[f32; 2]; 4] {
    let x = (index % COLUMNS) as f32 * 2.0 + 0.5;
    let y = (index / COLUMNS) as f32 * 2.0 + 0.5;
    [[x, y], [x + 1.0, y], [x + 1.0, y + 1.0], [x, y + 1.0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floats(bytes: &[u8]) -> Vec<f32> {
        bytes.chunks_exact(4).map(|b| f32::from_ne_bytes(b.try_into().unwrap())).collect()
    }

    #[test]
    fn every_texel_reads_back_as_the_shader_reads_it() {
        let mut atlas = Atlas::empty();
        atlas.size = 256;
        atlas.pixels = (0..256u32 * 256).map(|i| (i * 7 + i / 256) as u8).collect();
        let packed = pack_field(&atlas);
        assert_eq!(packed.len() % 16, 0);
        let floats = floats(&packed);
        for (at, &texel) in atlas.pixels.iter().enumerate() {
            assert_eq!((floats[at / 3] as u32 >> (8 * (at % 3))) & 255, u32::from(texel));
        }
    }

    #[test]
    fn the_widest_atlas_and_the_most_letters_fit_their_buffers() {
        let mut atlas = Atlas::empty();
        atlas.pixels = vec![255; (MAX_SIDE * MAX_SIDE) as usize];
        assert_eq!(pack_field(&atlas).len(), FIELD_BYTES as usize);
        let quad = Quad { corners: [[0.0; 3]; 4], uv: [0.0; 4], fill: [0; 4], line: [0; 4], glow: [0; 4], params: [0.0; 4] };
        let mut letters = Vec::new();
        pack_letters(&mut letters, &vec![quad; MAX_LETTERS], 256);
        assert_eq!(letters.len(), LETTERS_BYTES as usize);
    }
}
