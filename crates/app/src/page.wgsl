// Draws one tile of a page, one texel per physical pixel unless it is being stretched,
// or a highlight on top of a page.

struct Uniforms {
    place: vec4<f32>,      // left, top, width and height on the screen, in physical pixels
    viewport: vec4<f32>,   // the same for the whole screen
    source: vec4<f32>,     // the same for the tile without its border, in texels; for a
                           // highlight, its colour and opacity
    texture_size: vec2<f32>,
    background: f32,
    foreground: f32,
    gamma: f32,
    sharpness: f32,
    flags: u32,
    opacity: f32,                  // of a card that is fading in
}

const DARK: u32 = 1u;
const GREY: u32 = 2u;          // the texture has a single channel
const LINEAR_TARGET: u32 = 4u; // the target encodes sRGB itself
const SEPIA: u32 = 8u;
const TURN: u32 = 4u;           // the first of the two bits with the quarter turns, clockwise

// What black ink and white paper become. Other colours go in between.
const SEPIA_INK: vec3<f32> = vec3<f32>(0.225, 0.165, 0.105);
const SEPIA_PAPER: vec3<f32> = vec3<f32>(0.965, 0.925, 0.840);

@group(0) @binding(0) var<uniform> tile: Uniforms;
@group(1) @binding(0) var texels: texture_2d<f32>;
@group(1) @binding(1) var smooth_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // The corners of a strip of two triangles.
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let position = (tile.place.xy + corner * tile.place.zw - tile.viewport.xy) / tile.viewport.zw;
    return vec4<f32>(position.x * 2.0 - 1.0, 1.0 - position.y * 2.0, 0.0, 1.0);
}

fn decode(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn encode(c: vec3<f32>) -> vec3<f32> {
    let curve = 1.055 * pow(max(c, vec3<f32>(0.0031308)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(curve, c * 12.92, c <= vec3<f32>(0.0031308));
}

// L_out = L_bg + (L_fg - L_bg) (1 - L)^gamma in OKLab, leaving a and b alone.
fn darken(rgb: vec3<f32>) -> vec3<f32> {
    let lms = pow(max(vec3<f32>(
        dot(rgb, vec3<f32>(0.41222146, 0.53633255, 0.051445995)),
        dot(rgb, vec3<f32>(0.2119035, 0.6806995, 0.10739696)),
        dot(rgb, vec3<f32>(0.08830246, 0.28171885, 0.6299787)),
    ), vec3<f32>(0.0)), vec3<f32>(1.0 / 3.0));
    let lightness = dot(lms, vec3<f32>(0.21045426, 0.7936178, -0.004072047));
    let a = dot(lms, vec3<f32>(1.9779985, -2.4285922, 0.4505937));
    let b = dot(lms, vec3<f32>(0.025904037, 0.78277177, -0.80867577));

    let ink = clamp(1.0 - lightness, 0.0, 1.0);
    let inverted = tile.background + (tile.foreground - tile.background) * pow(ink, tile.gamma);

    let roots = vec3<f32>(
        inverted + 0.39633778 * a + 0.21580376 * b,
        inverted - 0.105561346 * a - 0.06385417 * b,
        inverted - 0.08948418 * a - 1.2914855 * b,
    );
    let cubes = roots * roots * roots;
    return clamp(vec3<f32>(
        dot(cubes, vec3<f32>(4.0767417, -3.3077116, 0.23096994)),
        dot(cubes, vec3<f32>(-1.268438, 2.6097574, -0.3413194)),
        dot(cubes, vec3<f32>(-0.0041960863, -0.7034186, 1.7076147)),
    ), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn page_colour(uv: vec2<f32>) -> vec3<f32> {
    let texel = textureSampleLevel(texels, smooth_sampler, uv, 0.0);
    return select(texel.rgb, texel.rrr, (tile.flags & GREY) != 0u);
}

// Moves each pixel away from the average of its four neighbours. Flat areas, such as
// the fills in a plot, keep their colour. The tile's border has the neighbours of the
// pixels at its edge.
fn sharpened(uv: vec2<f32>) -> vec3<f32> {
    let centre = page_colour(uv);
    if tile.sharpness == 0.0 {
        return centre;
    }
    let step = 1.0 / tile.texture_size;
    let around = page_colour(uv + vec2<f32>(step.x, 0.0)) + page_colour(uv - vec2<f32>(step.x, 0.0))
        + page_colour(uv + vec2<f32>(0.0, step.y)) + page_colour(uv - vec2<f32>(0.0, step.y));
    let change = tile.sharpness * (centre - around / 4.0);
    return clamp(centre + change, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let seen = (position.xy - tile.place.xy) / tile.place.zw;
    // Tiles are rendered as they are in the document, whatever way the page is turned.
    var inside = seen;
    switch (tile.flags >> TURN) & 3u {
        case 1u: { inside = vec2<f32>(seen.y, 1.0 - seen.x); }
        case 2u: { inside = 1.0 - seen; }
        case 3u: { inside = vec2<f32>(1.0 - seen.y, seen.x); }
        default: {}
    }
    var colour = sharpened((tile.source.xy + inside * tile.source.zw) / tile.texture_size);
    if (tile.flags & DARK) != 0u {
        colour = encode(darken(decode(colour)));
    }
    if (tile.flags & SEPIA) != 0u {
        colour = mix(SEPIA_INK, SEPIA_PAPER, colour);
    }
    if (tile.flags & LINEAR_TARGET) != 0u {
        colour = decode(colour);
    }
    return vec4<f32>(colour, tile.opacity);
}

fn highlight_colour(paper: vec3<f32>) -> vec4<f32> {
    var colour = mix(paper, tile.source.rgb, tile.source.a);
    if (tile.flags & LINEAR_TARGET) != 0u {
        colour = decode(colour);
    }
    return vec4<f32>(colour, 1.0);
}

// Like a highlighter pen, which colours the paper and leaves the ink as it is. On light
// pages the colour is multiplied with what is there, so that black stays black.
@fragment
fn highlight_light() -> @location(0) vec4<f32> {
    return highlight_colour(vec3<f32>(1.0));
}

// On dark ones the inverse is, so that white stays white.
@fragment
fn highlight_dark() -> @location(0) vec4<f32> {
    return highlight_colour(vec3<f32>(0.0));
}
