struct Rect {
    left: i32, top: i32, right: i32, bottom: i32,
}
struct Transform {
    slide: array<f32, 2>, inverse_rotation: array<f32, 3>, offset: array<f32, 2>,
}
struct Plan {
    bounds: Rect, edge: u32, transform: Transform,
    rgb_center: array<f32, 2>, rgb_scale: array<f32, 3>,
    rgb_x: array<f32, 3>, rgb_y: array<f32, 3>,
    blur: array<f32, 4>, seam_blur: array<f32, 2>, seam_width: array<f32, 2>,
    exposure: f32,
}
struct Frame {
    source: Rect, destination: Rect, intermediate: Rect,
    source_format: u32, target_format: u32, identity: u32, transforms: u32,
    plan: Plan, shutter: array<Transform, 32>,
}

@group(0) @binding(0) var<storage, read> input_image: array<u32>;
@group(0) @binding(1) var<storage, read_write> output_image: array<u32>;
@group(0) @binding(2) var<storage, read_write> blur_image: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> frame: Frame;

override HAS_BLUR: bool = true;

const ARGB8 = 0u;
const ARGB16 = 1u;
const ARGB32 = 2u;
const BGRA8 = 3u;
const BGRA32 = 4u;
const WIDE_COORDINATE = 8388608.0;

fn inside(rect: Rect, p: vec2<i32>) -> bool {
    return p.x >= rect.left && p.y >= rect.top && p.x < rect.right && p.y < rect.bottom;
}
fn pixel_index(rect: Rect, p: vec2<i32>) -> u32 {
    return u32(p.y - rect.top) * u32(rect.right - rect.left) + u32(p.x - rect.left);
}
fn words(format: u32) -> u32 {
    if format == ARGB16 { return 2u; }
    if format == ARGB32 || format == BGRA32 { return 4u; }
    return 1u;
}
fn read_pixel(p: vec2<i32>, premultiply: bool) -> vec4<f32> {
    if !inside(frame.source, p) { return vec4<f32>(0.0); }
    let format = frame.source_format;
    let i = pixel_index(frame.source, p) * words(format);
    let bits = input_image[i];
    var color: vec4<f32>;
    switch format {
        case ARGB8, BGRA8: {
            color = vec4<f32>(f32(bits & 255u), f32((bits >> 8u) & 255u), f32((bits >> 16u) & 255u), f32(bits >> 24u)) / 255.0;
        }
        case ARGB16: {
            let next = input_image[i + 1u];
            color = vec4<f32>(f32(bits & 65535u), f32(bits >> 16u), f32(next & 65535u), f32(next >> 16u)) / 32768.0;
        }
        default: {
            color = vec4<f32>(bitcast<f32>(bits), bitcast<f32>(input_image[i + 1u]),
                bitcast<f32>(input_image[i + 2u]), bitcast<f32>(input_image[i + 3u]));
        }
    }
    if format < BGRA8 { return color.yzwx; }
    let rgba = color.zyxw;
    if premultiply { return vec4<f32>(rgba.rgb * rgba.a, rgba.a); }
    return rgba;
}
fn store_pixel(p: vec2<i32>, rgba: vec4<f32>, convert_alpha: bool) {
    let format = frame.target_format;
    let i = pixel_index(frame.destination, p) * words(format);
    var color = rgba.wxyz;
    if format >= BGRA8 {
        var rgb = rgba.rgb;
        if convert_alpha {
            rgb = vec3<f32>(0.0);
            if rgba.a > 0.0 { rgb = rgba.rgb / rgba.a; }
        }
        color = vec4<f32>(rgb.bgr, rgba.a);
    }
    switch format {
        case ARGB8, BGRA8: {
            let q = vec4<u32>(floor(clamp(color, vec4<f32>(0.0), vec4<f32>(1.0)) * 255.0 + 0.5));
            output_image[i] = q.x | (q.y << 8u) | (q.z << 16u) | (q.w << 24u);
        }
        case ARGB16: {
            let q = vec4<u32>(floor(clamp(color, vec4<f32>(0.0), vec4<f32>(1.0)) * 32768.0 + 0.5));
            output_image[i] = q.x | (q.y << 16u);
            output_image[i + 1u] = q.z | (q.w << 16u);
        }
        default: {
            let q = bitcast<vec4<u32>>(color);
            output_image[i] = q.x;
            output_image[i + 1u] = q.y;
            output_image[i + 2u] = q.z;
            output_image[i + 3u] = q.w;
        }
    }
}
fn imod(value: i32, period: i32) -> i32 {
    let rem = value % period;
    return select(rem, rem + period, rem < 0);
}
// 遠方では f32 の仮数と指数から整数部分の剰余を求める。
fn periodic(base: f32, delta: i32, start: i32, period: i32) -> i32 {
    if abs(base) < WIDE_COORDINATE {
        return imod(imod(i32(base), period) + delta - imod(start, period), period);
    }
    let bits = bitcast<u32>(abs(base));
    let exponent = i32((bits >> 23u) & 255u) - 150;
    let mantissa = (bits & 8388607u) | 8388608u;
    var rem = i32(mantissa % u32(period));
    for (var i = 0; i < exponent; i++) { rem = (rem * 2) % period; }
    rem = select(rem, -rem, base < 0.0);
    return imod(rem + delta - imod(start, period), period);
}
fn map_axis(base: f32, delta: i32, start: i32, end: i32, period_size: i32, intermediate: bool) -> i32 {
    if abs(base) < 2147483520.0 {
        let position = i32(base) + delta;
        if position >= start && position < end { return position; }
    }
    if end <= start || period_size <= 0 { return end; }
    switch frame.plan.edge {
        case 0u: {
            let p = periodic(base, delta, start, period_size * 2);
            if intermediate || p < period_size { return start + p; }
            return start + period_size * 2 - 1 - p;
        }
        case 1u: { return start + periodic(base, delta, start, period_size); }
        case 2u: { return select(end - 1, start, base < f32(start)); }
        default: { return end; }
    }
}
fn read_tap(rect: Rect, p: vec2<i32>, intermediate: bool) -> vec4<f32> {
    if !inside(rect, p) { return vec4<f32>(0.0); }
    if intermediate { return blur_image[pixel_index(rect, p)]; }
    return read_pixel(p, true);
}
fn blend(left: vec4<f32>, right: vec4<f32>, amount: f32) -> vec4<f32> {
    return left + (right - left) * amount;
}
fn interpolate(point: vec2<f32>, intermediate: bool) -> vec4<f32> {
    let p = point - vec2<f32>(0.5);
    let base = floor(p);
    let fraction = p - base;
    let bounds = frame.plan.bounds;
    var rect = bounds;
    if intermediate { rect = frame.intermediate; }
    let width = bounds.right - bounds.left;
    let height = bounds.bottom - bounds.top;

    let x0 = map_axis(base.x, 0, rect.left, rect.right, width, intermediate);
    let y0 = map_axis(base.y, 0, rect.top, rect.bottom, height, intermediate);
    let a = read_tap(rect, vec2<i32>(x0, y0), intermediate);
    if all(fraction == vec2<f32>(0.0)) { return a; }

    let x1 = map_axis(base.x, 1, rect.left, rect.right, width, intermediate);
    let y1 = map_axis(base.y, 1, rect.top, rect.bottom, height, intermediate);
    let b = read_tap(rect, vec2<i32>(x1, y0), intermediate);
    let c = read_tap(rect, vec2<i32>(x0, y1), intermediate);
    let d = read_tap(rect, vec2<i32>(x1, y1), intermediate);
    return blend(blend(a, c, fraction.y), blend(b, d, fraction.y), fraction.x);
}
fn seam(point: vec2<f32>) -> vec4<f32> {
    var color = interpolate(point, false);
    if frame.plan.edge > 1u { return color; }
    let bounds = frame.plan.bounds;
    let starts = vec2<i32>(bounds.left, bounds.top);
    let sizes = vec2<i32>(bounds.right, bounds.bottom) - starts;
    for (var i = 0u; i < 2u; i++) {
        let size = f32(sizes[i]);
        let radius = frame.plan.seam_blur[i];
        let width = frame.plan.seam_width[i];
        if size <= 0.0 || radius == 0.0 || width == 0.0 { continue; }
        let offset = point[i] - f32(starts[i]);
        var local = offset - size * floor(offset / size);
        if abs(offset) >= WIDE_COORDINATE {
            let whole = floor(point[i]);
            local = f32(periodic(whole, 0, starts[i], sizes[i])) + (point[i] - whole);
        }
        let weight = max(0.0, 1.0 - min(local, size - local) / width);
        if weight == 0.0 { continue; }
        var delta = vec2<f32>(0.0);
        delta[i] = radius;
        let a = interpolate(point - delta, false);
        let b = interpolate(point + delta, false);
        color = blend(color, (a + b) * 0.5, 0.5 * (weight * weight * (3.0 - 2.0 * weight)));
    }
    return color;
}
fn blur_first(point: vec2<f32>) -> vec4<f32> {
    let axis = vec2<f32>(frame.plan.blur[0], frame.plan.blur[1]);
    let radius = length(axis);
    if radius == 0.0 { return seam(point); }
    let steps = i32(ceil(radius));
    let step = 1.0 / radius;
    var pixel = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = -steps; i <= steps; i++) {
        let distance = clamp(f32(i) * step, -1.0, 1.0);
        let weight = min(radius + 1.0 - abs(f32(i)), 1.0);
        pixel += seam(point + axis * distance) * weight;
        total += weight;
    }
    return pixel / total;
}
fn wide_blur(point: vec2<f32>, axis: vec2<f32>) -> vec4<f32> {
    let radius = length(axis);
    if radius == 0.0 { return blur_first(point); }
    let raster_weight = clamp(radius - 1.0, 0.0, 1.0);
    let steps = i32(ceil(radius));
    let step = 1.0 / radius;
    var direct = vec4<f32>(0.0);
    var raster = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = -steps; i <= steps; i++) {
        let distance = clamp(f32(i) * step, -1.0, 1.0);
        let weight = min(radius + 1.0 - abs(f32(i)), 1.0);
        let at = point + axis * distance;
        if raster_weight < 1.0 { direct += blur_first(at) * weight; }
        if raster_weight > 0.0 { raster += interpolate(at, true) * weight; }
        total += weight;
    }
    if raster_weight == 0.0 { return direct / total; }
    if raster_weight == 1.0 { return raster / total; }
    return blend(direct / total, raster / total, raster_weight);
}
fn filtered(point: vec2<f32>) -> vec4<f32> {
    if !HAS_BLUR { return seam(point); }
    let a = vec2<f32>(frame.plan.blur[0], frame.plan.blur[1]);
    let b = vec2<f32>(frame.plan.blur[2], frame.plan.blur[3]);
    let extent = max(length(a), length(b));
    if extent == 0.0 { return seam(point); }
    let weight = clamp((extent - 6.0) * 0.5, 0.0, 1.0);
    let across = max(abs(a.x), abs(a.y));
    let cross = max(abs(b.x), abs(b.y));
    let i_steps = i32(ceil(across));
    let j_steps = i32(ceil(cross));
    let i_step = select(0.0, 1.0 / across, across > 0.0);
    let j_step = select(0.0, 1.0 / cross, cross > 0.0);
    var pixel = vec4<f32>(0.0);
    var total = 0.0;
    if weight < 1.0 {
        for (var j = -j_steps; j <= j_steps; j++) {
            let v = clamp(f32(j) * j_step, -1.0, 1.0);
            for (var i = -i_steps; i <= i_steps; i++) {
                let u = clamp(f32(i) * i_step, -1.0, 1.0);
                let w = (across + 1.0 - abs(f32(i))) * (cross + 1.0 - abs(f32(j)));
                pixel += seam(point + u * a + v * b) * w;
                total += w;
            }
        }
        pixel /= total;
        if weight == 0.0 { return pixel; }
    }
    let wide = wide_blur(point, b);
    if weight == 1.0 { return wide; }
    return blend(pixel, wide, weight);
}

fn shade(position: vec2<f32>, t: Transform, separated: bool) -> vec4<f32> {
    let d = position - vec2<f32>(t.slide[0], t.slide[1]);
    let point = vec2<f32>(
        t.offset[0] + t.inverse_rotation[0] * d.x + t.inverse_rotation[1] * d.y,
        t.offset[1] - t.inverse_rotation[2] * d.x + t.inverse_rotation[0] * d.y,
    );
    var color = vec4<f32>(0.0);
    let count = select(1u, 3u, separated);
    let center = vec2<f32>(frame.plan.rgb_center[0], frame.plan.rgb_center[1]);
    for (var i = 0u; i < count; i++) {
        var at = point;
        if separated {
            let offset = vec2<f32>(frame.plan.rgb_x[i], frame.plan.rgb_y[i]);
            at = center + (point - center - offset) * frame.plan.rgb_scale[i];
        }
        let sample = filtered(at);
        if !separated {
            color = sample;
        } else {
            color[i] = sample[i];
            color.a = max(color.a, sample.a);
        }
    }
    return vec4<f32>(color.rgb * frame.plan.exposure, color.a);
}

@compute @workgroup_size(16, 16)
fn first_pass(@builtin(global_invocation_id) id: vec3<u32>) {
    let rect = frame.intermediate;
    let p = vec2<i32>(rect.left, rect.top) + vec2<i32>(id.xy);
    if inside(rect, p) {
        blur_image[pixel_index(rect, p)] = blur_first(vec2<f32>(p) + vec2<f32>(0.5));
    }
}

@compute @workgroup_size(16, 16)
fn render_frame(@builtin(global_invocation_id) id: vec3<u32>) {
    let rect = frame.destination;
    let p = vec2<i32>(rect.left, rect.top) + vec2<i32>(id.xy);
    if !inside(rect, p) { return; }
    if frame.identity != 0u && frame.source_format == frame.target_format {
        let count = words(frame.target_format);
        let dst = pixel_index(rect, p) * count;
        if inside(frame.source, p) {
            let src = pixel_index(frame.source, p) * count;
            for (var i = 0u; i < count; i++) { output_image[dst + i] = input_image[src + i]; }
        } else {
            for (var i = 0u; i < count; i++) { output_image[dst + i] = 0u; }
        }
        return;
    }
    if frame.identity != 0u {
        store_pixel(p, read_pixel(p, true), true);
        return;
    }
    var separated = false;
    for (var i = 0u; i < 3u; i++) {
        separated = separated || frame.plan.rgb_scale[i] != 1.0
            || frame.plan.rgb_x[i] != 0.0 || frame.plan.rgb_y[i] != 0.0;
    }
    let position = vec2<f32>(p) + vec2<f32>(0.5);
    var color = vec4<f32>(0.0);
    let count = max(1u, frame.transforms);
    for (var i = 0u; i < count; i++) {
        var transform = frame.plan.transform;
        if frame.transforms != 0u { transform = frame.shutter[i]; }
        color += shade(position, transform, separated);
    }
    color /= f32(count);
    store_pixel(p, color, true);
}
