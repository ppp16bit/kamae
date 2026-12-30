struct Globals {
    view_projection: mat4x4<f32>,
    eye: vec4<f32>,
    to_light: vec4<f32>,
    fill: vec4<f32>,
    mode: vec4<i32>,
    screen: vec4<f32>,
    ball: vec4<f32>,
    ghost: vec4<f32>,
    floor: vec4<f32>,
    grid_ink: vec4<f32>,
    shadow: vec4<f32>,
    crop: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    reach: vec4<f32>,
    sun: mat4x4<f32>,
    sun_shape: vec4<f32>,
    sun_reach: vec4<f32>,
}

struct Actor {
    highlight: vec4<i32>,
    contour_ink: vec4<f32>,
    volume_ink: vec4<f32>,
    flat_fills: array<vec4<f32>, 52>,
    bones: array<mat4x4<f32>, 52>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> actor: Actor;
@group(2) @binding(0) var sun_map: texture_depth_2d;
@group(2) @binding(1) var sun_sampler: sampler_comparison;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) surface: u32,
    @location(3) bone: u32,
}

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(perspective, centroid) world: vec3<f32>,
    @location(1) @interpolate(perspective, centroid) normal: vec3<f32>,
    @location(2) @interpolate(flat) surface: u32,
    @location(3) @interpolate(flat) bone: i32,
}

const CLAY_STYLE = 0;
const FLAT_STYLE = 1;
const ATARI_STYLE = 2;
const SILHOUETTE_STYLE = 3;
const CONSTRUCTION_STYLE = 4;
const BLOCKS_STYLE = 5;
const SHADED = 6;
const DEPTH = 7;
const NORMALS = 8;
const EDGES = 9;
const BODY = 0u;
const JOINT = 1u;
const WAIST = 2u;
const MARK = 3u;
const CONTOUR = 4u;
const FACE = 5u;
const EDGE_LEFT = 6u;
const EDGE_RIGHT = 7u;
const BLOCK = 8u;
const KNOB = 9u;
const NOWHERE = vec4(0.0, 0.0, 2.0, 1.0);

fn is_edge(surface: u32) -> bool {
    return surface == EDGE_LEFT || surface == EDGE_RIGHT;
}

fn is_block(surface: u32) -> bool {
    return surface == BLOCK || surface == KNOB;
}

fn is_left_out(surface: u32) -> bool {
    if actor.highlight.z == 1 {
        return false;
    }
    let has_blocks = globals.mode.x == BLOCKS_STYLE;
    return has_blocks != (is_block(surface) || is_edge(surface));
}

fn casts_nothing(surface: u32) -> bool {
    return surface == MARK || surface == CONTOUR
        || is_edge(surface) || is_left_out(surface);
}

fn is_hidden(in: VertexIn) -> bool {
    if is_left_out(in.surface) {
        return true;
    }
    let mode = globals.mode.x;
    if is_edge(in.surface) {
        return mode == CLAY_STYLE || mode == SILHOUETTE_STYLE || mode == DEPTH || mode == NORMALS;
    }
    let has_volume = mode == CONSTRUCTION_STYLE || mode == ATARI_STYLE;
    if in.surface == CONTOUR && !(has_volume && globals.mode.y == 1) {
        return true;
    }
    return actor.flat_fills[in.bone].a == 0.0
        || ((mode == CONSTRUCTION_STYLE || mode >= DEPTH) && in.surface == MARK);
}

fn on_screen(clip: vec4<f32>, direction: vec3<f32>) -> vec2<f32> {
    let normal = globals.view_projection * vec4(normalize(direction), 0.0);
    let outward = (normal.xy - clip.xy / clip.w * normal.w) * globals.screen.xy;
    return outward / max(length(outward), 1e-6);
}

fn pushed(world: vec4<f32>, direction: vec3<f32>, width: f32) -> vec4<f32> {
    let clip = globals.view_projection * world;
    let push = on_screen(clip, direction) * width / globals.screen.xy;
    return vec4(clip.xy + push * clip.w, clip.zw);
}

fn edge_corner(world: vec3<f32>, along: vec3<f32>, surface: u32) -> vec4<f32> {
    let lifted = mix(world, globals.eye.xyz, EDGE_LIFT);
    let clip = globals.view_projection * vec4(lifted, 1.0);
    let ahead = on_screen(clip, along);
    let left = vec2(-ahead.y, ahead.x) * select(-1.0, 1.0, surface == EDGE_LEFT);
    let push = (left + ahead) * globals.screen.z * EDGE_SHARE / globals.screen.xy;
    return vec4(clip.xy + push * clip.w, clip.zw);
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let bone = actor.bones[in.bone];
    let world = bone * vec4(in.position, 1.0);
    var out: VertexOut;
    out.clip = globals.view_projection * world;
    out.world = world.xyz;
    out.normal = (bone * vec4(in.normal, 0.0)).xyz;
    out.surface = in.surface;
    if in.surface == CONTOUR {
        let lifted = world.xyz + normalize(globals.eye.xyz - world.xyz) * CONTOUR_LIFT;
        out.clip = pushed(vec4(lifted, 1.0), out.normal, globals.screen.z * CONTOUR_SHARE);
    }
    if is_edge(in.surface) {
        out.clip = edge_corner(world.xyz, out.normal, in.surface);
    }
    if is_hidden(in) {
        out.clip = NOWHERE;
    }
    out.bone = i32(in.bone);
    return out;
}

const CONTOUR_LIFT = 0.004;
const CONTOUR_SHARE = 0.4;
const EDGE_LIFT = 0.0015;
const EDGE_SHARE = 0.5;
const CLAY = vec3(0.60, 0.50, 0.42);
const KEY = vec3(1.00, 0.96, 0.90);
const SKY = vec3(0.24, 0.27, 0.32);
const GROUND = vec3(0.10, 0.085, 0.075);
const SELECTED = vec3(0.22, 0.52, 0.95);
const WRAP = 0.15;
const EDGE_DARKENING = 0.35;

@vertex
fn vs_outline(in: VertexIn) -> @builtin(position) vec4<f32> {
    if (in.surface >= MARK && in.surface != KNOB) || is_hidden(in) {
        return NOWHERE;
    }
    let bone = actor.bones[in.bone];
    let normal = (bone * vec4(in.normal, 0.0)).xyz;
    return pushed(bone * vec4(in.position, 1.0), normal, globals.screen.z);
}

@fragment
fn fs_outline() -> @location(0) vec4<f32> {
    return vec4(actor.contour_ink.rgb, 1.0);
}

@vertex
fn vs_shadow(in: VertexIn) -> @builtin(position) vec4<f32> {
    if casts_nothing(in.surface) {
        return NOWHERE;
    }
    let world = actor.bones[in.bone] * vec4(in.position, 1.0);
    let fallen = world.xyz - globals.shadow.xyz * max(world.y, 0.0);
    return globals.view_projection * vec4(fallen.x, 0.0, fallen.z, 1.0);
}

@fragment
fn fs_shadow() -> @location(0) vec4<f32> {
    return vec4(0.0, 0.0, 0.0, globals.shadow.w);
}

@vertex
fn vs_cast(in: VertexIn) -> @builtin(position) vec4<f32> {
    if casts_nothing(in.surface) {
        return NOWHERE;
    }
    return globals.sun * (actor.bones[in.bone] * vec4(in.position, 1.0));
}

const SUN_LIFT = 0.004;
const SUN_BIAS = 0.0015;
const QUICK_SEARCHES = 12;
const QUICK_SAMPLES = 24;
const HARD_SAMPLES = 16;
const PROBES = 8;
const GOLDEN_TURN = mat2x2(-0.7373688, 0.6754903, -0.6754903, -0.7373688);

struct SunPlace {
    center: vec2<f32>,
    tilt: vec2<f32>,
    depth: f32,
    radius: f32,
}

fn sun_at(place: SunPlace, offset: vec2<f32>) -> f32 {
    let uv = place.center + offset * vec2(1.0, -1.0) / globals.sun_shape.y;
    let compared = clamp((place.depth + dot(place.tilt, offset)) / globals.sun_shape.x, 0.0, 1.0);
    let inside = all(uv >= vec2(0.0)) && all(uv <= vec2(1.0));
    return select(1.0, textureSampleCompareLevel(sun_map, sun_sampler, uv, compared), inside);
}

fn sampled_sun(place: SunPlace, samples: i32, is_near_a_shadow: bool) -> f32 {
    let step = place.radius / sqrt(f32(samples));
    var turn = vec2(1.0, 0.0);
    var lit = 0.0;
    for (var index = 0; index < PROBES; index++) {
        lit += sun_at(place, turn * sqrt(f32(samples - index) - 0.5) * step);
        turn = GOLDEN_TURN * turn;
    }
    if lit == 0.0 || (lit == f32(PROBES) && !is_near_a_shadow) {
        return lit / f32(PROBES);
    }
    for (var index = PROBES; index < samples; index++) {
        lit += sun_at(place, turn * sqrt(f32(samples - index) - 0.5) * step);
        turn = GOLDEN_TURN * turn;
    }
    return lit / f32(samples);
}

fn sunlit(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    let span = globals.sun_shape.x;
    let width = globals.sun_shape.y;
    let spread = globals.sun_shape.z;
    let size = vec2<f32>(textureDimensions(sun_map));
    let texel = width / size.x;
    let lifted = globals.sun * vec4(world + normal * (SUN_LIFT + texel), 1.0);
    let depth = lifted.z * span - SUN_BIAS;
    let sharp = texel * 1.5;
    let search = clamp(spread * depth, sharp, width * 0.5);
    if any(abs(lifted.xy) > vec2(1.0 + 2.0 * search / width)) {
        return 1.0;
    }
    let turned = globals.sun * vec4(normal, 0.0);
    let leaning = vec3(turned.xy * width * 0.5, -turned.z * span);
    let tilt = leaning.xy / max(leaning.z, 0.2);
    var place = SunPlace(lifted.xy * vec2(0.5, -0.5) + 0.5, tilt, depth, sharp);
    if spread <= 0.0 {
        return sampled_sun(place, HARD_SAMPLES, false);
    }

    let detail = select(1, 2, globals.mode.z == 1);
    let searches = QUICK_SEARCHES * detail;
    let step = search / sqrt(f32(searches));
    var turn = vec2(1.0, 0.0);
    var total = 0.0;
    var found = 0.0;
    for (var index = 0; index < searches; index++) {
        let offset = turn * sqrt(f32(index) + 0.5) * step;
        turn = GOLDEN_TURN * turn;
        let uv = place.center + offset * vec2(1.0, -1.0) / width;
        if any(uv < vec2(0.0)) || any(uv >= vec2(1.0)) {
            continue;
        }
        let near = textureLoad(sun_map, vec2<i32>(uv * size), 0) * span;
        if near < depth + dot(tilt, offset) {
            total += near;
            found += 1.0;
        }
    }
    if found == 0.0 {
        return 1.0;
    }
    place.radius = clamp(spread * (depth - total / found), sharp, search);
    return sampled_sun(place, QUICK_SAMPLES * detail, true);
}

@vertex
fn vs_floor(@builtin(vertex_index) index: u32) -> GridOut {
    let corner = vec2(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let place = globals.floor.xy + corner * globals.sun_reach.x;
    return GridOut(globals.view_projection * vec4(place.x, 0.0, place.y, 1.0), place);
}

@fragment
fn fs_floor(in: GridOut) -> @location(0) vec4<f32> {
    let lit = sunlit(vec3(in.place.x, 0.0, in.place.y), vec3(0.0, 1.0, 0.0));
    return vec4(0.0, 0.0, 0.0, globals.shadow.w * (1.0 - lit));
}

struct GridOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) place: vec2<f32>,
}

@vertex
fn vs_grid(@builtin(vertex_index) index: u32) -> GridOut {
    let corner = vec2(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let place = globals.floor.xy + corner * globals.floor.z;
    return GridOut(globals.view_projection * vec4(place.x, 0.0, place.y, 1.0), place);
}

const SMALL_SQUARE = 0.25;
const LARGE_SQUARE = 1.0;
const GRID_LINE = 0.0013;

fn grid_lines(place: vec2<f32>, pixel: vec2<f32>, square: f32) -> f32 {
    let away = abs(fract(place / square - 0.5) - 0.5) * square;
    let half_line = max(globals.floor.w * GRID_LINE, 1.0) * 0.5;
    let covered = clamp(half_line + 0.5 - away / pixel, vec2(0.0), vec2(1.0));
    let sparse = 1.0 - smoothstep(vec2(0.1), vec2(0.4), pixel * half_line * 2.0 / square);
    let lines = covered * sparse;
    return max(lines.x, lines.y);
}

@fragment
fn fs_grid(in: GridOut) -> @location(0) vec4<f32> {
    let pixel = max(fwidth(in.place), vec2(1e-6));
    let small = grid_lines(in.place, pixel, SMALL_SQUARE) * 0.45;
    let large = grid_lines(in.place, pixel, LARGE_SQUARE);
    let distance = length(in.place - globals.floor.xy) / globals.floor.z;
    let alpha = max(small, large) * globals.grid_ink.a * (1.0 - smoothstep(0.3, 1.0, distance));
    return vec4(globals.grid_ink.rgb * alpha, alpha);
}

@vertex
fn vs_stamp(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>) -> InkOut {
    let place = (position.xy - globals.crop.xy) / globals.crop.zw;
    return InkOut(vec4(place, 0.0, 1.0), color);
}

@fragment
fn fs_stamp(in: InkOut) -> @location(0) vec4<f32> {
    return vec4(in.color, 1.0);
}

struct InkOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(perspective, centroid) color: vec3<f32>,
}

@vertex
fn vs_ink(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>) -> InkOut {
    return InkOut(globals.view_projection * vec4(position, 1.0), color);
}

@fragment
fn fs_ink(in: InkOut) -> @location(0) vec4<f32> {
    return vec4(in.color, 1.0);
}

@vertex
fn vs_covered(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>) -> InkOut {
    return InkOut(globals.view_projection * vec4(position, 1.0), color);
}

@fragment
fn fs_covered(in: InkOut) -> @location(0) vec4<f32> {
    return vec4(in.color, 1.0) * globals.ghost.x;
}

@vertex
fn vs_ghost(in: VertexIn) -> @builtin(position) vec4<f32> {
    if !is_edge(in.surface) || actor.highlight.z == 1 {
        return NOWHERE;
    }
    let bone = actor.bones[in.bone];
    let along = (bone * vec4(in.normal, 0.0)).xyz;
    return edge_corner((bone * vec4(in.position, 1.0)).xyz, along, in.surface);
}

@fragment
fn fs_ghost() -> @location(0) vec4<f32> {
    return vec4(actor.contour_ink.rgb, 1.0) * globals.ghost.x * 0.6;
}

struct BallOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) place: vec2<f32>,
}

const HALO = 3.2;

@vertex
fn vs_ball(@builtin(vertex_index) index: u32) -> BallOut {
    return ball_corner(index);
}

fn ball_corner(index: u32) -> BallOut {
    let corner = (vec2(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0) * HALO;
    let across = globals.right.xyz * corner.x + globals.up.xyz * corner.y;
    let world = globals.ball.xyz + across * globals.ball.w;
    return BallOut(globals.view_projection * vec4(world, 1.0), corner);
}

fn ball(place: vec2<f32>) -> vec4<f32> {
    let away = length(place);
    let edge = max(fwidth(away), 1e-4);
    let solid = 1.0 - smoothstep(1.0 - edge, 1.0 + edge, away);
    let depth = sqrt(max(1.0 - away * away, 0.0));
    let normal = vec3(place, depth);
    let limb = mix(vec3(0.95, 0.30, 0.02), vec3(1.0, 0.66, 0.09), pow(depth, 0.8));
    let lit = max(dot(normal, normalize(vec3(-0.45, 0.6, 0.65))), 0.0);
    let shine = pow(lit, 24.0);
    let body = limb * (0.45 + 0.75 * lit) + vec3(1.0, 0.9, 0.6) * shine * 0.8;
    let glow = max(1.0 - (away - 1.0) / (HALO - 1.0), 0.0);
    let halo = (0.20 + 0.25 * globals.ghost.z) * glow * glow * glow;
    let light = vec4(1.0, 0.62, 0.15, 1.0) * halo;
    return mix(light, vec4(body * globals.ghost.w, 1.0), solid);
}

@fragment
fn fs_ball(in: BallOut) -> @location(0) vec4<f32> {
    return ball(in.place);
}

@vertex
fn vs_veil(@builtin(vertex_index) index: u32) -> BallOut {
    return ball_corner(index);
}

@fragment
fn fs_veil(in: BallOut) -> @location(0) vec4<f32> {
    return ball(in.place) * 0.35;
}

const CEL_SHADE = 0.5;
const CEL_EDGE = 0.02;

fn cel(in: VertexOut) -> f32 {
    let amount = globals.sun_shape.w;
    if amount <= 0.0 {
        return 1.0;
    }
    let n = normalize(in.normal);
    let toward = dot(n, globals.to_light.xyz);
    let edge = max(CEL_EDGE, globals.ghost.y);
    var lit = smoothstep(-edge, edge, toward - 0.06 - edge);
    if lit > 0.0 {
        lit = min(lit, sunlit(in.world, n));
    }
    return 1.0 - amount * CEL_SHADE * (1.0 - lit);
}

const DARKEST_PLANE = 0.42;
const PLANE_SHADOW = 0.45;

fn planes(in: VertexOut) -> f32 {
    let n = normalize(in.normal);
    let toward = dot(n, globals.to_light.xyz);
    let tone = mix(DARKEST_PLANE, 1.0, pow(toward * 0.5 + 0.5, 1.4));
    let amount = globals.sun_shape.w;
    if amount <= 0.0 || toward <= 0.0 {
        return tone;
    }
    return tone * (1.0 - amount * PLANE_SHADOW * (1.0 - sunlit(in.world, n)));
}

fn clay(in: VertexOut) -> vec3<f32> {
    let n = normalize(in.normal);
    let to_eye = normalize(globals.eye.xyz - in.world);
    let facing = clamp(dot(n, to_eye), 0.0, 1.0);
    let wrapped = max((dot(n, globals.to_light.xyz) + WRAP) / (1.0 + WRAP), 0.0);
    var lit = 1.0;
    let amount = globals.sun_shape.w;
    let toward = dot(n, globals.to_light.xyz);
    if amount > 0.0 && toward > 0.0 {
        lit = 1.0 - amount * (1.0 - sunlit(in.world, n)) * smoothstep(0.0, 0.2, toward);
    }
    let key = pow(wrapped, 1.3) * KEY * lit;
    let sky = mix(GROUND, SKY, n.y * 0.5 + 0.5);
    let fill = sky * mix(0.35, 1.25, facing) * globals.fill.x;
    let edge = 1.0 - EDGE_DARKENING * pow(1.0 - facing, 3.0);
    var tint = 1.0;
    if in.surface == JOINT || in.surface == WAIST {
        tint = 0.7;
    } else if in.surface == MARK {
        tint = 0.3;
    }
    let base = select(CLAY, actor.flat_fills[in.bone].rgb, actor.highlight.z == 1);
    return base * tint * (key + fill) * edge;
}

fn decoded(color: vec3<f32>) -> vec3<f32> {
    let high = pow((color + 0.055) / 1.055, vec3(2.4));
    return select(high, color / 12.92, color <= vec3(0.04045));
}

const FARTHEST = 0.2;
const GRAY_WEIGHTS = vec3(0.2126, 0.7152, 0.0722);
const GRAY_LIFT = 1.25;

fn depth_shade(world: vec3<f32>) -> vec3<f32> {
    let away = dot(world - globals.eye.xyz, globals.forward.xyz);
    let near = (globals.reach.y - away) / (globals.reach.y - globals.reach.x);
    return decoded(vec3(mix(FARTHEST, 1.0, clamp(near, 0.0, 1.0))));
}

fn normal_shade(normal: vec3<f32>) -> vec3<f32> {
    let n = normalize(normal);
    let seen = vec3(
        dot(n, globals.right.xyz),
        dot(n, globals.up.xyz),
        -dot(n, globals.forward.xyz),
    );
    return decoded(seen * 0.5 + 0.5);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if in.surface == CONTOUR {
        return vec4(actor.volume_ink.rgb, 1.0);
    }
    if is_edge(in.surface) {
        return vec4(actor.contour_ink.rgb, 1.0);
    }
    switch globals.mode.x {
        case SHADED: {
            return vec4(vec3(dot(clay(in), GRAY_WEIGHTS) * GRAY_LIFT), 1.0);
        }
        case DEPTH: {
            return vec4(depth_shade(in.world), 1.0);
        }
        case NORMALS: {
            return vec4(normal_shade(in.normal), 1.0);
        }
        case EDGES: {
            return vec4(0.0, 0.0, 0.0, 1.0);
        }
        default: {}
    }
    var color = vec3(0.0);
    if globals.mode.x == CLAY_STYLE {
        color = clay(in);
    } else if globals.mode.x != SILHOUETTE_STYLE {
        color = actor.flat_fills[in.bone].rgb;
        if in.surface == MARK {
            color = actor.contour_ink.rgb;
        } else if globals.mode.x == ATARI_STYLE && actor.highlight.z == 0 {
            return vec4(0.0);
        } else if globals.mode.x == BLOCKS_STYLE {
            color *= planes(in);
        } else if globals.mode.x != ATARI_STYLE {
            color *= cel(in);
        }
    }
    if in.bone == actor.highlight.x {
        color = mix(color, SELECTED * (0.35 + color), 0.55);
    }
    if in.bone == actor.highlight.y {
        color = color * 1.12 + 0.03;
    }
    return vec4(color, 1.0);
}
