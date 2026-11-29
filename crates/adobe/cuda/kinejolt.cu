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

struct Image {
    unsigned long long address;
    long long stride;
    Rect rect;
    unsigned int format;
};

static_assert(sizeof(FramePlan) == 128, "FramePlan ABI");
static_assert(sizeof(Image) == 40, "Image ABI");

struct Pixel {
    float channels[4];
};

__device__ static char* pixel_address(const Image& image, int x, int y) {
    // AE と Premiere Pro の GPU 画像は、どちらも矩形の上端から行を数える。
    long long row = y - image.rect.top;
    int pixel_size = image.format == 2 ? 8 : 16;
    return reinterpret_cast<char*>(image.address) + row * image.stride
        + (long long)(x - image.rect.left) * pixel_size;
}

__device__ static Pixel raw_pixel(const Image& image, int x, int y, bool premultiply) {
    if (x < image.rect.left || x >= image.rect.right || y < image.rect.top || y >= image.rect.bottom) {
        return {};
    }
    const char* address = pixel_address(image, x, y);
    Pixel sample;
    for (int i = 0; i < 4; ++i) {
        int index = i == 3 ? 3 : 2 - i;
        if (image.format == 2) {
            unsigned short half = reinterpret_cast<const unsigned short*>(address)[index];
            asm("cvt.f32.f16 %0, %1;" : "=f"(sample.channels[i]) : "h"(half));
        } else {
            sample.channels[i] = reinterpret_cast<const float*>(address)[index];
        }
    }
    if (premultiply && image.format != 0) {
        for (int i = 0; i < 3; ++i) sample.channels[i] *= sample.channels[3];
    }
    return sample;
}

__device__ static void write_pixel(const Image& image, int x, int y, Pixel sample, bool unpremultiply) {
    char* address = pixel_address(image, x, y);
    if (unpremultiply && image.format != 0) {
        for (int i = 0; i < 3; ++i) {
            sample.channels[i] = sample.channels[3] > 0 ? sample.channels[i] / sample.channels[3] : 0;
        }
    }
    for (int i = 0; i < 4; ++i) {
        int index = i == 3 ? 3 : 2 - i;
        if (image.format == 2) {
            unsigned short half;
            asm("cvt.rn.f16.f32 %0, %1;" : "=h"(half) : "f"(sample.channels[i]));
            reinterpret_cast<unsigned short*>(address)[index] = half;
        } else {
            reinterpret_cast<float*>(address)[index] = sample.channels[i];
        }
    }
}

__device__ static int modulo(int value, int size) {
    int res = value % size;
    return res < 0 ? res + size : res;
}

__device__ static bool map_coordinate(int& x, int start, int end, unsigned int edge) {
    int size = end - start;
    if (size <= 0) return false;
    int local = x - start;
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
            if (local < 0 || local >= size) return false;
    }
    x = start + local;
    return true;
}

__device__ static Pixel tap(const Image& image, const FramePlan& plan, int x, int y) {
    if (!map_coordinate(x, plan.bounds.left, plan.bounds.right, plan.edge)
        || !map_coordinate(y, plan.bounds.top, plan.bounds.bottom, plan.edge)) {
        return {};
    }
    return raw_pixel(image, x, y, true);
}

__device__ static Pixel bilinear(const Image& image, const FramePlan& plan, float x, float y) {
    x -= 0.5f;
    y -= 0.5f;
    int ix = __float2int_rd(x);
    int iy = __float2int_rd(y);
    float u = x - ix;
    float v = y - iy;
    Pixel a = tap(image, plan, ix, iy);
    if (u == 0.0f && v == 0.0f) return a;
    Pixel b = tap(image, plan, ix + 1, iy);
    Pixel c = tap(image, plan, ix, iy + 1);
    Pixel d = tap(image, plan, ix + 1, iy + 1);
    for (int i = 0; i < 4; ++i) {
        float left = a.channels[i] + (c.channels[i] - a.channels[i]) * v;
        float right = b.channels[i] + (d.channels[i] - b.channels[i]) * v;
        a.channels[i] = left + (right - left) * u;
    }
    return a;
}

__device__ static bool has_seam(const FramePlan& plan) {
    return plan.edge <= 1 && ((plan.seam_blur[0] > 0 && plan.seam_width[0] > 0)
        || (plan.seam_blur[1] > 0 && plan.seam_width[1] > 0));
}

__device__ static Pixel seam(const Image& image, const FramePlan& plan, float x, float y) {
    Pixel sample = bilinear(image, plan, x, y);
    if (!has_seam(plan)) return sample;
    for (int axis = 0; axis < 2; ++axis) {
        float size = axis == 0 ? plan.bounds.right - plan.bounds.left : plan.bounds.bottom - plan.bounds.top;
        float offset = axis == 0 ? x - plan.bounds.left : y - plan.bounds.top;
        float radius = plan.seam_blur[axis];
        float width = plan.seam_width[axis];
        if (size <= 0 || radius == 0 || width == 0) continue;
        float local = offset - size * floorf(offset / size);
        float weight = fmaxf(0.0f, 1.0f - fminf(local, size - local) / width);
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

__device__ static Pixel stratified_blur(const Image& image, const FramePlan& plan, float x, float y) {
    constexpr int max_radius = 128;
    constexpr int samples = 2 * max_radius + 1;
    Pixel sample = {};
    for (int i = -max_radius; i <= max_radius; ++i) {
        // CPU と同じ、中心対称で両軸を等間隔に覆うサンプルの組を使う。
        int j = (i * i * i + max_radius) % samples;
        if (j < 0) j += samples;
        j -= max_radius;
        float u = (float)i / max_radius;
        float v = (float)j / max_radius;
        Pixel tap = seam(image, plan,
            x + u * plan.blur[0] + v * plan.blur[2],
            y + u * plan.blur[1] + v * plan.blur[3]);
        for (int c = 0; c < 4; ++c) sample.channels[c] += tap.channels[c];
    }
    for (int c = 0; c < 4; ++c) sample.channels[c] /= samples;
    return sample;
}

__device__ static Pixel filtered(const Image& image, const FramePlan& plan, float x, float y) {
    float across = fmaxf(fabsf(plan.blur[0]), fabsf(plan.blur[1]));
    float cross = fmaxf(fabsf(plan.blur[2]), fabsf(plan.blur[3]));
    float extent = fmaxf(across, cross);
    if (extent == 0.0f) return seam(image, plan, x, y);
    float blend = fminf(fmaxf((extent - 6.0f) * 0.5f, 0.0f), 1.0f);
    if (blend == 1.0f) return stratified_blur(image, plan, x, y);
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
    if (blend != 0.0f) {
        Pixel wide = stratified_blur(image, plan, x, y);
        for (int c = 0; c < 4; ++c) sample.channels[c] += (wide.channels[c] - sample.channels[c]) * blend;
    }
    return sample;
}

extern "C" __global__ void kinejolt_render(Image input, Image output, FramePlan plan, unsigned int identity) {
    int x = output.rect.left + (int)(blockIdx.x * blockDim.x + threadIdx.x);
    int y = output.rect.top + (int)(blockIdx.y * blockDim.y + threadIdx.y);
    if (x >= output.rect.right || y >= output.rect.bottom) return;
    if (identity) {
        write_pixel(output, x, y, raw_pixel(input, x, y, false), false);
        return;
    }

    float dx = x + 0.5f - plan.slide[0];
    float dy = y + 0.5f - plan.slide[1];
    float px = plan.transform_offset[0] + plan.inverse_rotation[0] * dx + plan.inverse_rotation[1] * dy;
    float py = plan.transform_offset[1] - plan.inverse_rotation[2] * dx + plan.inverse_rotation[0] * dy;
    bool separated = false;
    for (int i = 0; i < 3; ++i) {
        separated |= plan.rgb_inverse_scale[i] != 1.0f || plan.rgb_offset_x[i] != 0.0f || plan.rgb_offset_y[i] != 0.0f;
    }
    Pixel color = {};
    if (separated) {
        for (int i = 0; i < 3; ++i) {
            float cx = plan.rgb_center[0] + (px - plan.rgb_center[0] - plan.rgb_offset_x[i]) * plan.rgb_inverse_scale[i];
            float cy = plan.rgb_center[1] + (py - plan.rgb_center[1] - plan.rgb_offset_y[i]) * plan.rgb_inverse_scale[i];
            Pixel sample = filtered(input, plan, cx, cy);
            color.channels[i] = sample.channels[i];
            color.channels[3] = fmaxf(color.channels[3], sample.channels[3]);
        }
    } else {
        color = filtered(input, plan, px, py);
    }
    for (int i = 0; i < 3; ++i) color.channels[i] *= plan.exposure;
    write_pixel(output, x, y, color, true);
}
