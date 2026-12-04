struct Rect {
    int left, top, right, bottom;
};

struct FramePlan {
    Rect bounds;
    unsigned int edge;
    float slide[2], inverse_rotation[3], transform_offset[2], rgb_center[2];
    float rgb_inverse_scale[3], rgb_offset_x[3], rgb_offset_y[3];
    float blur[4], seam_blur[2], seam_width[2];
    float exposure;
};

struct Transform {
    float slide[2], inverse_rotation[3], transform_offset[2];
};

struct ShutterTransforms {
    unsigned int count;
    Transform transforms[32];
};

enum ImageFormat : unsigned int {
    AE_BGRA_F32,
    PR_BGRA_F32,
    PR_BGRA_F16,
    PR_BGRA_8,
    PR_ARGB_8,
};

struct Image {
    unsigned long long address;
    long long stride;
    Rect rect;
    unsigned int format;
};

static_assert(sizeof(FramePlan) == 128, "FramePlan ABI");
static_assert(sizeof(Transform) == 28, "Transform ABI");
static_assert(sizeof(ShutterTransforms) == 900, "ShutterTransforms ABI");
static_assert(sizeof(Image) == 40, "Image ABI");

struct Pixel {
    float channels[4];
};

__device__ static char* pixel_address(const Image& image, int x, int y) {
    // AE と Premiere Pro の GPU 画像は、どちらも矩形の上端から行を数える。
    long long row = y - image.rect.top;
    int pixel_size = image.format >= PR_BGRA_8 ? 4 : image.format == PR_BGRA_F16 ? 8 : 16;
    return reinterpret_cast<char*>(image.address) + row * image.stride
        + (long long)(x - image.rect.left) * pixel_size;
}

__device__ static bool straight_alpha(const Image& image) {
    return image.format != AE_BGRA_F32 && image.format != PR_ARGB_8;
}

__device__ static Pixel raw_pixel(const Image& image, int x, int y, bool premultiply) {
    if (x < image.rect.left || x >= image.rect.right || y < image.rect.top || y >= image.rect.bottom) {
        return {};
    }
    const char* address = pixel_address(image, x, y);
    Pixel sample;
    for (int i = 0; i < 4; ++i) {
        int index = image.format == PR_ARGB_8 ? (i + 1) % 4 : i == 3 ? 3 : 2 - i;
        if (image.format == PR_BGRA_F16) {
            unsigned short half = reinterpret_cast<const unsigned short*>(address)[index];
            asm("cvt.f32.f16 %0, %1;" : "=f"(sample.channels[i]) : "h"(half));
        } else if (image.format >= PR_BGRA_8) {
            sample.channels[i] = (float)reinterpret_cast<const unsigned char*>(address)[index] / 255.0f;
        } else {
            sample.channels[i] = reinterpret_cast<const float*>(address)[index];
        }
    }
    if (premultiply && straight_alpha(image)) {
        for (int i = 0; i < 3; ++i) sample.channels[i] *= sample.channels[3];
    }
    return sample;
}

__device__ static void write_pixel(const Image& image, int x, int y, Pixel sample, bool unpremultiply) {
    char* address = pixel_address(image, x, y);
    if (unpremultiply && straight_alpha(image)) {
        for (int i = 0; i < 3; ++i) {
            sample.channels[i] = sample.channels[3] > 0 ? sample.channels[i] / sample.channels[3] : 0;
        }
    }
    for (int i = 0; i < 4; ++i) {
        int index = image.format == PR_ARGB_8 ? (i + 1) % 4 : i == 3 ? 3 : 2 - i;
        if (image.format == PR_BGRA_F16) {
            unsigned short half;
            float value = sample.channels[i];
            // 露出が半精度の表現域を超えた場合、有限値のまま格納する。
            if (unpremultiply && i < 3 && isfinite(value)) {
                value = fminf(65504.0f, fmaxf(-65504.0f, value));
            }
            asm("cvt.rn.f16.f32 %0, %1;" : "=h"(half) : "f"(value));
            reinterpret_cast<unsigned short*>(address)[index] = half;
        } else if (image.format >= PR_BGRA_8) {
            float byte = fminf(1.0f, fmaxf(0.0f, sample.channels[i])) * 255.0f;
            reinterpret_cast<unsigned char*>(address)[index] = (unsigned char)roundf(byte);
        } else {
            reinterpret_cast<float*>(address)[index] = sample.channels[i];
        }
    }
}

__device__ static int modulo(long long value, int size) {
    int res = (int)(value % size);
    return res < 0 ? res + size : res;
}

__device__ static bool map_coordinate(long long& x, int start, int end, unsigned int edge) {
    if (x >= start && x < end) return true;
    int size = end - start;
    if (size <= 0) return false;
    long long local = x - start;
    switch (edge) {
        case 0:
            local = modulo(local, 2 * size);
            if (local >= size) local = 2 * size - 1 - local;
            break;
        case 1:
            local = modulo(local, size);
            break;
        case 2:
            local = local < 0 ? 0 : (local < size ? local : size - 1);
            break;
        default:
            return false;
    }
    x = start + local;
    return true;
}

__device__ static Pixel tap(const Image& image, const FramePlan& plan, long long x, long long y) {
    if (!map_coordinate(x, plan.bounds.left, plan.bounds.right, plan.edge)
        || !map_coordinate(y, plan.bounds.top, plan.bounds.bottom, plan.edge)) {
        return {};
    }
    return raw_pixel(image, (int)x, (int)y, true);
}

template <typename Read>
__device__ static Pixel interpolate(float x, float y, Read at) {
    x -= 0.5f;
    y -= 0.5f;
    long long ix = __float2ll_rd(x);
    long long iy = __float2ll_rd(y);
    float u = x - ix;
    float v = y - iy;
    Pixel a = at(ix, iy);
    if (u == 0.0f && v == 0.0f) return a;
    Pixel b = at(ix + 1, iy);
    Pixel c = at(ix, iy + 1);
    Pixel d = at(ix + 1, iy + 1);
    for (int i = 0; i < 4; ++i) {
        float left = a.channels[i] + (c.channels[i] - a.channels[i]) * v;
        float right = b.channels[i] + (d.channels[i] - b.channels[i]) * v;
        a.channels[i] = left + (right - left) * u;
    }
    return a;
}

__device__ static Pixel bilinear(const Image& image, const FramePlan& plan, float x, float y) {
    return interpolate(x, y, [&](long long ix, long long iy) { return tap(image, plan, ix, iy); });
}

__device__ static bool has_seam(const FramePlan& plan) {
    return plan.edge <= 1 && ((plan.seam_blur[0] > 0 && plan.seam_width[0] > 0)
        || (plan.seam_blur[1] > 0 && plan.seam_width[1] > 0));
}

__device__ static Pixel seam(const Image& image, const FramePlan& plan, float x, float y) {
    Pixel sample = bilinear(image, plan, x, y);
    if (!has_seam(plan)) return sample;
    for (int axis = 0; axis < 2; ++axis) {
        int start = axis == 0 ? plan.bounds.left : plan.bounds.top;
        int size = (axis == 0 ? plan.bounds.right : plan.bounds.bottom) - start;
        float position = axis == 0 ? x : y;
        float offset = position - start;
        float radius = plan.seam_blur[axis];
        float width = plan.seam_width[axis];
        if (size <= 0 || radius == 0 || width == 0) continue;
        float local = offset - size * floorf(offset / size);
        if (fabsf(offset) >= 8388608.0f) {
            // 画素位置が大きい場合は、境界からの距離を丸める前に周期へ戻す。
            long long pixel = __float2ll_rd(position);
            local = modulo(pixel - start, size) + (position - pixel);
        }
        float weight = fmaxf(0.0f, 1.0f - fminf(local, (float)size - local) / width);
        if (weight == 0.0f) continue;
        weight = 0.5f * weight * weight * (3.0f - 2.0f * weight);
        float dx = axis == 0 ? radius : 0.0f;
        float dy = axis == 1 ? radius : 0.0f;
        Pixel a = bilinear(image, plan, x - dx, y - dy);
        Pixel b = bilinear(image, plan, x + dx, y + dy);
        for (int i = 0; i < 4; ++i) {
            sample.channels[i] += ((a.channels[i] + b.channels[i]) * 0.5f - sample.channels[i]) * weight;
        }
    }
    return sample;
}

template <typename Read>
__device__ static Pixel blur_axis(float x, float y, float dx, float dy, Read read) {
    float length = hypotf(dx, dy);
    if (length == 0.0f) return read(x, y);
    int steps = (int)ceilf(length);
    float step = 1.0f / length;
    Pixel sample = {};
    float total = 0.0f;
    for (int i = -steps; i <= steps; ++i) {
        float distance = fminf(fmaxf(i * step, -1.0f), 1.0f);
        float weight = fminf(length + 1.0f - fabsf((float)i), 1.0f);
        Pixel tap = read(x + dx * distance, y + dy * distance);
        for (int c = 0; c < 4; ++c) sample.channels[c] += tap.channels[c] * weight;
        total += weight;
    }
    for (int c = 0; c < 4; ++c) sample.channels[c] /= total;
    return sample;
}

__device__ static Pixel blur_first(const Image& image, const FramePlan& plan, float x, float y) {
    return blur_axis(x, y, plan.blur[0], plan.blur[1],
        [&](float sx, float sy) { return seam(image, plan, sx, sy); });
}

__device__ static Pixel blend_pixels(Pixel left, Pixel right, float amount) {
    for (int c = 0; c < 4; ++c) left.channels[c] += (right.channels[c] - left.channels[c]) * amount;
    return left;
}

__device__ static Pixel blur_second(const Image& image, const Image& intermediate,
    const FramePlan& plan, float x, float y) {
    float dx = plan.blur[2], dy = plan.blur[3];
    // 直交軸が細いときは CPU と同じ座標で直接読み、中間面へ連続的に移行する。
    float raster_weight = fminf(fmaxf(hypotf(dx, dy) - 1.0f, 0.0f), 1.0f);
    auto direct = [&]() {
        return blur_axis(x, y, dx, dy,
            [&](float sx, float sy) { return blur_first(image, plan, sx, sy); });
    };
    if (raster_weight == 0.0f) return direct();
    Pixel raster = blur_axis(x, y, dx, dy, [&](float sx, float sy) {
        return interpolate(sx, sy, [&](long long ix, long long iy) {
            if (!intermediate.address) return blur_first(image, plan, ix + 0.5f, iy + 0.5f);
            const Rect& r = intermediate.rect;
            if (plan.edge <= 1 && (ix < r.left || ix >= r.right || iy < r.top || iy >= r.bottom)) {
                int times = plan.edge == 0 ? 2 : 1;
                ix = r.left + modulo(ix - r.left, (plan.bounds.right - plan.bounds.left) * times);
                iy = r.top + modulo(iy - r.top, (plan.bounds.bottom - plan.bounds.top) * times);
            } else if (plan.edge == 2) {
                ix = ix < r.left ? r.left : (ix < r.right ? ix : r.right - 1);
                iy = iy < r.top ? r.top : (iy < r.bottom ? iy : r.bottom - 1);
            }
            if (ix < r.left || ix >= r.right || iy < r.top || iy >= r.bottom) return Pixel{};
            return raw_pixel(intermediate, (int)ix, (int)iy, false);
        });
    });
    return raster_weight == 1.0f ? raster : blend_pixels(direct(), raster, raster_weight);
}

template <bool HasBlur>
__device__ static Pixel filtered(const Image& image, const Image& intermediate,
    const FramePlan& plan, float x, float y) {
    if constexpr (!HasBlur) return seam(image, plan, x, y);
    float across = fmaxf(fabsf(plan.blur[0]), fabsf(plan.blur[1]));
    float cross = fmaxf(fabsf(plan.blur[2]), fabsf(plan.blur[3]));
    float extent = fmaxf(hypotf(plan.blur[0], plan.blur[1]), hypotf(plan.blur[2], plan.blur[3]));
    if (extent == 0.0f) return seam(image, plan, x, y);
    float blend = fminf(fmaxf((extent - 6.0f) * 0.5f, 0.0f), 1.0f);
    if (blend == 1.0f) return blur_second(image, intermediate, plan, x, y);
    int across_steps = (int)ceilf(across);
    int cross_steps = (int)ceilf(cross);
    float across_step = across > 0.0f ? 1.0f / across : 0.0f;
    float cross_step = cross > 0.0f ? 1.0f / cross : 0.0f;
    Pixel sample = {};
    float total = 0.0f;
    for (int j = -cross_steps; j <= cross_steps; ++j) {
        float v = fminf(fmaxf(j * cross_step, -1.0f), 1.0f);
        float wy = cross + 1.0f - fabsf((float)j);
        for (int i = -across_steps; i <= across_steps; ++i) {
            float u = fminf(fmaxf(i * across_step, -1.0f), 1.0f);
            float weight = (across + 1.0f - fabsf((float)i)) * wy;
            Pixel tap = seam(image, plan,
                x + u * plan.blur[0] + v * plan.blur[2],
                y + u * plan.blur[1] + v * plan.blur[3]);
            for (int c = 0; c < 4; ++c) sample.channels[c] += tap.channels[c] * weight;
            total += weight;
        }
    }
    for (int c = 0; c < 4; ++c) sample.channels[c] /= total;
    return blend == 0.0f ? sample
        : blend_pixels(sample, blur_second(image, intermediate, plan, x, y), blend);
}

extern "C" __global__ void kinejolt_blur_first(Image input, Image intermediate,
    const __grid_constant__ FramePlan plan) {
    int x = intermediate.rect.left + (int)(blockIdx.x * blockDim.x + threadIdx.x);
    int y = intermediate.rect.top + (int)(blockIdx.y * blockDim.y + threadIdx.y);
    if (x >= intermediate.rect.right || y >= intermediate.rect.bottom) return;
    write_pixel(intermediate, x, y, blur_first(input, plan, x + 0.5f, y + 0.5f), false);
}

template <bool HasBlur>
__device__ static Pixel shade(const Image& input, const Image& intermediate, const FramePlan& plan,
    int x, int y, const float* slide, const float* inverse_rotation, const float* transform_offset,
    bool separated) {
    float dx = x + 0.5f - slide[0];
    float dy = y + 0.5f - slide[1];
    float px = transform_offset[0] + inverse_rotation[0] * dx + inverse_rotation[1] * dy;
    float py = transform_offset[1] - inverse_rotation[2] * dx + inverse_rotation[0] * dy;
    Pixel color = {};
    if (separated) {
        for (int i = 0; i < 3; ++i) {
            float cx = plan.rgb_center[0] + (px - plan.rgb_center[0] - plan.rgb_offset_x[i]) * plan.rgb_inverse_scale[i];
            float cy = plan.rgb_center[1] + (py - plan.rgb_center[1] - plan.rgb_offset_y[i]) * plan.rgb_inverse_scale[i];
            Pixel sample = filtered<HasBlur>(input, intermediate, plan, cx, cy);
            color.channels[i] = sample.channels[i];
            color.channels[3] = fmaxf(color.channels[3], sample.channels[3]);
        }
    } else {
        color = filtered<HasBlur>(input, intermediate, plan, px, py);
    }
    for (int i = 0; i < 3; ++i) color.channels[i] *= plan.exposure;
    return color;
}

template <bool HasBlur>
__device__ static void render_frame(const Image& input, const Image& output, const FramePlan& plan,
    unsigned int identity, const Image& intermediate, const ShutterTransforms& shutter) {
    int x = output.rect.left + (int)(blockIdx.x * blockDim.x + threadIdx.x);
    int y = output.rect.top + (int)(blockIdx.y * blockDim.y + threadIdx.y);
    if (x >= output.rect.right || y >= output.rect.bottom) return;
    if (identity) {
        write_pixel(output, x, y, raw_pixel(input, x, y, false), false);
        return;
    }

    bool separated = false;
    for (int i = 0; i < 3; ++i) {
        separated |= plan.rgb_inverse_scale[i] != 1.0f || plan.rgb_offset_x[i] != 0.0f || plan.rgb_offset_y[i] != 0.0f;
    }
    Pixel color = {};
    if (shutter.count == 0) {
        color = shade<HasBlur>(input, intermediate, plan, x, y, plan.slide, plan.inverse_rotation,
            plan.transform_offset, separated);
    } else {
        for (unsigned int i = 0; i < shutter.count; ++i) {
            const Transform& transform = shutter.transforms[i];
            Pixel sample = shade<HasBlur>(input, intermediate, plan, x, y, transform.slide,
                transform.inverse_rotation, transform.transform_offset, separated);
            for (int ch = 0; ch < 4; ++ch) color.channels[ch] += sample.channels[ch];
        }
        for (int ch = 0; ch < 4; ++ch) color.channels[ch] /= (float)shutter.count;
    }
    write_pixel(output, x, y, color, true);
}

extern "C" __global__ void kinejolt_render(Image input, Image output, const __grid_constant__ FramePlan plan,
    unsigned int identity, Image intermediate, const __grid_constant__ ShutterTransforms shutter) {
    render_frame<true>(input, output, plan, identity, intermediate, shutter);
}

extern "C" __global__ void kinejolt_render_unblurred(Image input, Image output, const __grid_constant__ FramePlan plan,
    unsigned int identity, Image intermediate, const __grid_constant__ ShutterTransforms shutter) {
    render_frame<false>(input, output, plan, identity, intermediate, shutter);
}
