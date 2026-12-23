// The letters of the lyrics. `field` is the glyph atlas as a signed distance field, three
// texels to a float; `letters` is the atlas's side, then five vectors a letter: its rectangle
// in the atlas (x, y, width, height), its fill, outline and glow colours, and its weight,
// outline width, glow reach and glow strength. Both are packed by `src/engine/src/gpu.rs`.

fn letter_texel(at: vec2<f32>) -> f32 {
    let index = u32(at.y) * u32(letters[0].x) + u32(at.x);
    let float = index / 3u;
    let texels = u32(field[float / 4u][float % 4u]);
    return f32((texels >> (8u * (index % 3u))) & 255u) / 255.0;
}

// The field at `local` (0 to 1) of the atlas rectangle, blended between its own texels only.
fn letter_field(rect: vec4<f32>, local: vec2<f32>) -> f32 {
    let last = rect.xy + rect.zw - 1.0;
    let at = clamp(rect.xy + local * rect.zw - 0.5, rect.xy, last);
    let low = floor(at);
    let high = min(low + 1.0, last);
    let part = at - low;
    let top = mix(letter_texel(low), letter_texel(vec2(high.x, low.y)), part.x);
    let bottom = mix(letter_texel(vec2(low.x, high.y)), letter_texel(high), part.x);
    return mix(top, bottom, part.y);
}

// Over, in premultiplied colour.
fn letter_over(under: vec4<f32>, rgb: vec3<f32>, a: f32) -> vec4<f32> {
    return vec4(rgb * a + under.rgb * (1.0 - a), a + under.a * (1.0 - a));
}

fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    // Each letter's quad covers the middle of its own 2 by 2 cell, 64 cells to a row.
    let cell = floor(input.uv * 0.5);
    let start = (u32(cell.y) * 64u + u32(cell.x)) * 5u + 1u;
    let rect = letters[start];
    let fill = letters[start + 1u];
    let line = letters[start + 2u];
    let glow = letters[start + 3u];
    let style = letters[start + 4u];

    let d = letter_field(rect, clamp(input.uv - cell * 2.0 - 0.5, vec2(0.0), vec2(1.0)));
    let soft = max(fwidth(d) * 0.75, 0.004);
    let edge = 0.5 - style.x;
    var colour = vec4(0.0);
    if style.z > 0.0 && glow.a > 0.0 {
        let begin = max(edge - style.z, 0.01);
        let t = clamp((d - begin) / max(edge - begin, 0.001), 0.0, 1.0);
        colour = letter_over(colour, glow.rgb, clamp(t * t * style.w, 0.0, 1.0) * glow.a);
    }
    if style.y > 0.0 && line.a > 0.0 {
        let outer = max(edge - style.y, 0.02);
        colour = letter_over(colour, line.rgb, smoothstep(outer - soft, outer + soft, d) * line.a);
    }
    colour = letter_over(colour, fill.rgb, smoothstep(edge - soft, edge + soft, d) * fill.a);
    if colour.a <= 0.002 {
        discard;
    }
    // The layers are blended as the settings' colours are given; the game wants linear light.
    return vec4(pow(colour.rgb / colour.a, vec3(2.2)), colour.a);
}
