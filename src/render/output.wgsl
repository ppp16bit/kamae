struct Output {
    background: vec4<f32>,
    other_squares: vec4<f32>,
    inset: vec4<f32>,
    inset_color: vec4<f32>,
    options: vec4<f32>,
}

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var<uniform> output: Output;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn linear_to_srgb(color: vec3<f32>) -> vec3<f32> {
    let c = clamp(color, vec3(0.0), vec3(1.0));
    let low = c * 12.92;
    let high = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3(0.0031308));
}

const SQUARE = 12.0;

fn background_at(position: vec2<f32>) -> vec4<f32> {
    let inside = all(position >= output.inset.xy) && all(position < output.inset.zw);
    if inside && output.inset_color.a > 0.0 {
        return output.inset_color;
    }
    let square = vec2<i32>(floor(position / SQUARE));
    if ((square.x + square.y) & 1) == 1 {
        return output.other_squares;
    }
    return output.background;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let drawn = textureLoad(scene, vec2<i32>(position.xy), 0);
    let composed = drawn + background_at(position.xy) * (1.0 - drawn.a);
    if composed.a <= 0.0 {
        return vec4(0.0);
    }
    let color = linear_to_srgb(composed.rgb / composed.a);
    return vec4(color * select(1.0, composed.a, output.options.x > 0.0), composed.a);
}
