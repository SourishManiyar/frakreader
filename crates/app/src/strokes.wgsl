// Straight strokes with round ends and smooth edges. A stroke may become thinner towards one end,
// down to a point, which makes the head of an arrow.

// Width and height of the screen in pixels. A uniform is a multiple of 16 bytes, so two are free.
@group(0) @binding(0) var<uniform> screen: vec4<f32>;

struct Out {
    @builtin(position) at: vec4<f32>,
    @location(0) spot: vec2<f32>,
    @location(1) @interpolate(flat) ends: vec4<f32>,
    @location(2) @interpolate(flat) colour: vec4<f32>,
    // Half of its width at both ends.
    @location(3) @interpolate(flat) half: vec2<f32>,
}

@vertex
fn vertex(
    @builtin(vertex_index) corner: u32,
    @location(0) ends: vec4<f32>,
    @location(1) colour: vec4<f32>,
    @location(2) widths: vec2<f32>,
) -> Out {
    let begin = ends.xy;
    let end = ends.zw;
    let way = end - begin;
    let long = length(way);
    let along = select(vec2<f32>(1.0, 0.0), way / max(long, 0.0001), long > 0.0001);
    let aside = vec2<f32>(-along.y, along.x);
    // A pixel more on all sides for the smooth edge.
    let reach = max(widths.x, widths.y) * 0.5 + 1.0;
    let middle = select(begin - along * reach, end + along * reach, (corner & 1u) == 1u);
    let spot = middle + aside * select(-reach, reach, (corner >> 1u) == 1u);
    var out: Out;
    out.at = vec4<f32>(spot.x / screen.x * 2.0 - 1.0, 1.0 - spot.y / screen.y * 2.0, 0.0, 1.0);
    out.spot = spot;
    out.ends = ends;
    out.colour = colour;
    out.half = widths * 0.5;
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let way = in.ends.zw - in.ends.xy;
    let part = clamp(dot(in.spot - in.ends.xy, way) / max(dot(way, way), 0.0001), 0.0, 1.0);
    let away = length(in.spot - in.ends.xy - part * way);
    let cover = clamp(mix(in.half.x, in.half.y, part) + 0.5 - away, 0.0, 1.0);
    // The colour comes multiplied by its opacity.
    return in.colour * cover;
}
