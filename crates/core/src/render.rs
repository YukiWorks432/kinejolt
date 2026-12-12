pub type Pixel = [f32; 4];

const HALF_PIXEL_LIMIT: i64 = 1 << (f32::MANTISSA_DIGITS - 1);

#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    #[default]
    Unfold = 0,
    Repeat = 1,
    Clamp = 2,
    Transparent = 3,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn unscaled_size(self, preview: [f32; 2]) -> [f32; 2] {
        [
            self.width() as f32 / preview[0],
            self.height() as f32 / preview[1],
        ]
    }

    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}

/// スライド・回転・拡縮をまとめた逆変換。CUDA と配置を共有する。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transform {
    pub slide: [f32; 2],
    pub inverse_rotation: [f32; 3],
    pub transform_offset: [f32; 2],
}

impl Transform {
    pub(crate) fn with_auto_zoom(mut self, bounds: Rect, amount: f32) -> Self {
        if amount == 0.0 || self.identity() || bounds.width() <= 1 || bounds.height() <= 1 {
            return self;
        }

        let [cx, cy] = [
            (f64::from(bounds.left) + f64::from(bounds.right)) * 0.5,
            (f64::from(bounds.top) + f64::from(bounds.bottom)) * 0.5,
        ];
        let [hx, hy] = [
            f64::from(bounds.width() - 1) * 0.5,
            f64::from(bounds.height() - 1) * 0.5,
        ];
        let [tx, ty] = self.slide.map(f64::from);
        let [ox, oy] = self.transform_offset.map(f64::from);
        let [cos, sin_x, sin_y] = self.inverse_rotation.map(f64::from);
        let [dx, dy] = [cx - tx, cy - ty];
        // 中心のずれに各軸の変動幅を加えると、四隅での最大のずれになる。
        let extent_x =
            ((ox - cx) + cos * dx + sin_x * dy).abs() + cos.abs() * hx + sin_x.abs() * hy;
        let extent_y =
            ((oy - cy) - sin_y * dx + cos * dy).abs() + sin_y.abs() * hx + cos.abs() * hy;
        let required = (extent_x / hx).max(extent_y / hy);
        if required <= 1.0 && amount != 1.0 {
            return self;
        }

        let mut zoom = 1.0 + f64::from(amount) * (required - 1.0).max(0.0);
        if amount == 1.0 {
            // 元画像の原点が離れている場合も、f32 の丸め幅は座標の大きさに比例する。
            let [x, y] = [dx.abs() + hx, dy.abs() + hy];
            let margin_x = cx.abs() + ((ox - cx).abs() + cos.abs() * x + sin_x.abs() * y) / zoom;
            let margin_y = cy.abs() + ((oy - cy).abs() + sin_y.abs() * x + cos.abs() * y) / zoom;
            let margin =
                (8.0 * f64::from(f32::EPSILON) * (margin_x / hx).max(margin_y / hy)).min(0.5);
            if required <= 1.0 && (required <= 1.0 - margin || self.covers(bounds)) {
                return self;
            }
            zoom /= 1.0 - margin;
        }
        // 逆変換後の座標を元画像の中心へ寄せる。スライド量は元のまま使う。
        self.inverse_rotation = self
            .inverse_rotation
            .map(|value| (f64::from(value) / zoom) as f32);
        self.transform_offset = [
            (cx + (ox - cx) / zoom) as f32,
            (cy + (oy - cy) / zoom) as f32,
        ];
        self
    }

    fn identity(self) -> bool {
        self.slide == [0.0; 2]
            && self.inverse_rotation == [1.0, 0.0, 0.0]
            && self.transform_offset == [0.0; 2]
    }

    fn covers(self, bounds: Rect) -> bool {
        let right = bounds.right - 1;
        let bottom = bounds.bottom - 1;
        let horizontal = (bounds.left as f32 + 0.5)..=(right as f32 + 0.5);
        let vertical = (bounds.top as f32 + 0.5)..=(bottom as f32 + 0.5);
        let [cos, sin_x, sin_y] = self.inverse_rotation;
        [
            (bounds.left, bounds.top),
            (right, bounds.top),
            (bounds.left, bottom),
            (right, bottom),
        ]
        .into_iter()
        .all(|(x, y)| {
            let dx = x as f32 + 0.5 - self.slide[0];
            let dy = y as f32 + 0.5 - self.slide[1];
            let within = |offset: f32, a: f32, b: f32, limits: &std::ops::RangeInclusive<f32>| {
                // GPU で積和の片方または両方が融合しても、端の画素中心を越えないか確認する。
                [offset + a * dx, a.mul_add(dx, offset)]
                    .into_iter()
                    .all(|first| {
                        limits.contains(&(first + b * dy)) && limits.contains(&b.mul_add(dy, first))
                    })
            };
            within(self.transform_offset[0], cos, sin_x, &horizontal)
                && within(self.transform_offset[1], -sin_y, cos, &vertical)
        })
    }

    fn input_point(self, x: i32, y: i32) -> [f32; 2] {
        let dx = x as f32 + 0.5 - self.slide[0];
        let dy = y as f32 + 0.5 - self.slide[1];
        let [cos, sin_x, sin_y] = self.inverse_rotation;
        [
            self.transform_offset[0] + cos * dx + sin_x * dy,
            self.transform_offset[1] - sin_y * dx + cos * dy,
        ]
    }
}

pub struct RenderPlan {
    frame: FramePlan,
    transforms: Vec<Transform>,
}

impl RenderPlan {
    pub(crate) fn new(mut frame: FramePlan, mut transforms: Vec<Transform>) -> Self {
        if let Some(first) = transforms.first().copied()
            && transforms.iter().all(|&transform| transform == first)
        {
            frame.slide = first.slide;
            frame.inverse_rotation = first.inverse_rotation;
            frame.transform_offset = first.transform_offset;
            transforms.clear();
        }
        Self { frame, transforms }
    }

    pub fn frame(&self) -> FramePlan {
        self.frame
    }

    pub fn transforms(&self) -> &[Transform] {
        &self.transforms
    }

    pub fn identity(&self) -> bool {
        self.transforms.is_empty() && self.frame.identity()
    }

    pub fn blur_intermediate_bounds(&self, output: Rect) -> Option<Rect> {
        self.frame.blur_bounds_for(output, &self.transforms)
    }

    pub fn pixel_with_blur(
        &self,
        x: i32,
        y: i32,
        read: impl Fn(i32, i32) -> Pixel,
        intermediate: Option<(Rect, &[Pixel])>,
    ) -> Pixel {
        if self.transforms.is_empty() {
            return self.frame.pixel_with_blur(x, y, read, intermediate);
        }
        let mut sum = [0.0; 4];
        for &transform in &self.transforms {
            let point = transform.input_point(x, y);
            let pixel = self.frame.shade(point, &read, intermediate);
            for (total, value) in sum.iter_mut().zip(pixel) {
                *total += value;
            }
        }
        sum.map(|value| value / self.transforms.len() as f32)
    }
}

/// CUDA 側と共有するパラメータ配置。画像座標は左上境界を整数、画素中心を N + 0.5 とする。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FramePlan {
    pub bounds: Rect,
    pub edge: u32,
    pub slide: [f32; 2],
    pub inverse_rotation: [f32; 3],
    pub transform_offset: [f32; 2],
    pub rgb_center: [f32; 2],
    pub rgb_inverse_scale: [f32; 3],
    pub rgb_offset_x: [f32; 3],
    pub rgb_offset_y: [f32; 3],
    pub blur: [f32; 4],
    pub seam_blur: [f32; 2],
    pub seam_width: [f32; 2],
    pub exposure: f32,
}

impl FramePlan {
    pub fn identity(self) -> bool {
        self.transform().identity()
            && !self.separated()
            && self.blur == [0.0; 4]
            && !self.has_seam_blur()
            && self.exposure == 1.0
    }

    /// 入力と出力の RGB は乗算済み。HDR の負値や 1 を超える値を保持する。
    pub fn pixel(self, x: i32, y: i32, read: impl Fn(i32, i32) -> Pixel) -> Pixel {
        self.pixel_with_blur(x, y, read, None)
    }

    /// フレーム描画では `blur_intermediate_bounds` の矩形に第一軸の値を保持する。
    pub fn pixel_with_blur(
        self,
        x: i32,
        y: i32,
        read: impl Fn(i32, i32) -> Pixel,
        intermediate: Option<(Rect, &[Pixel])>,
    ) -> Pixel {
        if self.identity() {
            return read(x, y);
        }
        self.shade(self.transform().input_point(x, y), &read, intermediate)
    }

    fn shade(
        self,
        point: [f32; 2],
        read: &impl Fn(i32, i32) -> Pixel,
        intermediate: Option<(Rect, &[Pixel])>,
    ) -> Pixel {
        if self.separated() {
            let mut pixel = [0.0_f32; 4];
            // 最大アルファにそろえ、各色の移動で広がった半透明の輪郭も保持する。
            for i in 0..3 {
                let sample = self.filtered(self.channel_point(point, i), read, intermediate);
                pixel[i] = sample[i] * self.exposure;
                pixel[3] = pixel[3].max(sample[3]);
            }
            pixel
        } else {
            let mut pixel = self.filtered(point, read, intermediate);
            for channel in &mut pixel[..3] {
                *channel *= self.exposure;
            }
            pixel
        }
    }

    fn transform(self) -> Transform {
        Transform {
            slide: self.slide,
            inverse_rotation: self.inverse_rotation,
            transform_offset: self.transform_offset,
        }
    }

    fn channel_point(self, point: [f32; 2], channel: usize) -> [f32; 2] {
        let offsets = [self.rgb_offset_x[channel], self.rgb_offset_y[channel]];
        std::array::from_fn(|axis| {
            self.rgb_center[axis]
                + (point[axis] - self.rgb_center[axis] - offsets[axis])
                    * self.rgb_inverse_scale[channel]
        })
    }

    /// 逆変換と第二軸のサンプルが参照する第一軸の領域。
    pub fn blur_intermediate_bounds(self, output: Rect) -> Option<Rect> {
        self.blur_bounds_for(output, &[])
    }

    fn blur_bounds_for(self, output: Rect, transforms: &[Transform]) -> Option<Rect> {
        let [ax, ay, bx, by] = self.blur;
        if self.blur_blend() == 0.0
            || [ax, ay] == [0.0; 2]
            || bx.hypot(by) <= 1.0
            || self.bounds.width() <= 0
            || self.bounds.height() <= 0
            || output.width() <= 0
            || output.height() <= 0
        {
            return None;
        }
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        let separated = self.separated();
        let original = [self.transform()];
        let transforms = if transforms.is_empty() {
            &original
        } else {
            transforms
        };
        for &transform in transforms {
            for x in [output.left, output.right - 1] {
                for y in [output.top, output.bottom - 1] {
                    let point = transform.input_point(x, y);
                    for channel in 0..if separated { 3 } else { 1 } {
                        let p = if separated {
                            self.channel_point(point, channel)
                        } else {
                            point
                        };
                        for axis in 0..2 {
                            min[axis] = min[axis].min(p[axis]);
                            max[axis] = max[axis].max(p[axis]);
                        }
                    }
                }
            }
        }
        let axis_range = |axis: usize, start: i32, end: i32, first: f32, second: f32| {
            // バイリニア参照と CPU/CUDA の丸め差に備えて余白を取る。
            let left = ((min[axis] - second.abs() - 0.5).floor() as i64).saturating_sub(1);
            let right = ((max[axis] + second.abs() - 0.5).floor() as i64).saturating_add(3);
            if self.edge <= Edge::Repeat as u32 {
                let period = (end - start)
                    * if self.edge == Edge::Unfold as u32 {
                        2
                    } else {
                        1
                    };
                let span = right.saturating_sub(left);
                if span >= i64::from(period) {
                    return (start, start + period);
                }
                // 遠方の画素中心は f32 で表せないので、一周期の近くに中間面を置く。
                if left < -HALF_PIXEL_LIMIT || right > HALF_PIXEL_LIMIT {
                    let first =
                        start + (left - i64::from(start)).rem_euclid(i64::from(period)) as i32;
                    (first, first + span as i32)
                } else {
                    (left as i32, right as i32)
                }
            } else {
                let halo = first.abs().ceil() as i32 + 1;
                let low = start - halo;
                let high = end + halo;
                (
                    left.clamp(i64::from(low), i64::from(high - 1)) as i32,
                    right.clamp(i64::from(low + 1), i64::from(high)) as i32,
                )
            }
        };
        let (left, right) = axis_range(0, self.bounds.left, self.bounds.right, ax, bx);
        let (top, bottom) = axis_range(1, self.bounds.top, self.bounds.bottom, ay, by);
        Some(Rect {
            left,
            top,
            right,
            bottom,
        })
    }

    /// 第一軸のぼかしを画素中心で評価する。
    pub fn blur_intermediate_pixel(
        self,
        x: i32,
        y: i32,
        read: &impl Fn(i32, i32) -> Pixel,
    ) -> Pixel {
        self.blur_first([x as f32 + 0.5, y as f32 + 0.5], read)
    }

    fn blur_first(self, point: [f32; 2], read: &impl Fn(i32, i32) -> Pixel) -> Pixel {
        blur_axis(point, [self.blur[0], self.blur[1]], |point| {
            self.seam(point, read)
        })
    }

    fn wide_blur(
        self,
        point: [f32; 2],
        read: &impl Fn(i32, i32) -> Pixel,
        intermediate: Option<(Rect, &[Pixel])>,
    ) -> Pixel {
        let axis = [self.blur[2], self.blur[3]];
        // 細いぼかしは変形後の座標で評価し、再補間による直交方向の広がりを避ける。
        let raster_weight = (axis[0].hypot(axis[1]) - 1.0).clamp(0.0, 1.0);
        let direct = || blur_axis(point, axis, |p| self.blur_first(p, read));
        if raster_weight == 0.0 {
            return direct();
        }
        let raster = blur_axis(point, axis, |p| {
            interpolate(p, |x, y| match intermediate {
                Some((rect, samples)) => self.intermediate_sample(rect, samples, x, y),
                None => self.blur_first([x as f32 + 0.5, y as f32 + 0.5], read),
            })
        });
        if raster_weight == 1.0 {
            raster
        } else {
            blend_pixels(direct(), raster, raster_weight)
        }
    }

    fn separated(self) -> bool {
        self.rgb_inverse_scale != [1.0; 3]
            || self.rgb_offset_x != [0.0; 3]
            || self.rgb_offset_y != [0.0; 3]
    }

    fn has_seam_blur(self) -> bool {
        self.edge <= Edge::Repeat as u32
            && ((self.seam_blur[0] > 0.0 && self.seam_width[0] > 0.0)
                || (self.seam_blur[1] > 0.0 && self.seam_width[1] > 0.0))
    }

    fn blur_blend(self) -> f32 {
        let [ax, ay, bx, by] = self.blur;
        ((ax.hypot(ay).max(bx.hypot(by)) - 6.0) * 0.5).clamp(0.0, 1.0)
    }

    fn filtered(
        self,
        point: [f32; 2],
        read: &impl Fn(i32, i32) -> Pixel,
        intermediate: Option<(Rect, &[Pixel])>,
    ) -> Pixel {
        if self.blur == [0.0; 4] {
            return self.seam(point, read);
        }
        let across = self.blur[0].abs().max(self.blur[1].abs());
        let cross = self.blur[2].abs().max(self.blur[3].abs());
        // アニメーション中も描画が飛ばないよう、半径6～8でサンプル方式を補間する。
        let blend = self.blur_blend();
        let wide = || self.wide_blur(point, read, intermediate);
        if blend == 1.0 {
            return wide();
        }
        let across_steps = across.ceil() as i32;
        let cross_steps = cross.ceil() as i32;
        let across_step = if across > 0.0 { across.recip() } else { 0.0 };
        let cross_step = if cross > 0.0 { cross.recip() } else { 0.0 };
        let mut pixel = [0.0; 4];
        let mut total = 0.0;
        for j in -cross_steps..=cross_steps {
            let y = (j as f32 * cross_step).clamp(-1.0, 1.0);
            let wy = cross + 1.0 - j.abs() as f32;
            for i in -across_steps..=across_steps {
                let x = (i as f32 * across_step).clamp(-1.0, 1.0);
                let weight = (across + 1.0 - i.abs() as f32) * wy;
                let sample = self.seam(
                    [
                        point[0] + x * self.blur[0] + y * self.blur[2],
                        point[1] + x * self.blur[1] + y * self.blur[3],
                    ],
                    read,
                );
                for k in 0..4 {
                    pixel[k] += sample[k] * weight;
                }
                total += weight;
            }
        }
        let pixel = pixel.map(|channel| channel / total);
        if blend == 0.0 {
            return pixel;
        }
        blend_pixels(pixel, wide(), blend)
    }

    fn intermediate_sample(self, rect: Rect, pixels: &[Pixel], x: i64, y: i64) -> Pixel {
        let map = |value: i64, start: i32, end: i32, size: i32| {
            let (start, end) = (i64::from(start), i64::from(end));
            if (start..end).contains(&value) {
                return value;
            }
            match self.edge {
                0 | 1 => {
                    let period = i64::from(size) * if self.edge == 0 { 2 } else { 1 };
                    start + (value - start).rem_euclid(period)
                }
                2 => value.clamp(start, end - 1),
                _ => value,
            }
        };
        let x = map(x, rect.left, rect.right, self.bounds.width()) - i64::from(rect.left);
        let y = map(y, rect.top, rect.bottom, self.bounds.height()) - i64::from(rect.top);
        if x >= 0 && x < i64::from(rect.width()) && y >= 0 && y < i64::from(rect.height()) {
            pixels[y as usize * rect.width() as usize + x as usize]
        } else {
            [0.0; 4]
        }
    }

    fn seam(self, point: [f32; 2], read: &impl Fn(i32, i32) -> Pixel) -> Pixel {
        let mut pixel = self.bilinear(point, read);
        if !self.has_seam_blur() {
            return pixel;
        }
        let sizes = [self.bounds.width(), self.bounds.height()];
        let starts = [self.bounds.left, self.bounds.top];
        for axis in 0..2 {
            let size = sizes[axis] as f32;
            let radius = self.seam_blur[axis];
            let width = self.seam_width[axis];
            if size <= 0.0 || radius == 0.0 || width == 0.0 {
                continue;
            }
            let offset = point[axis] - starts[axis] as f32;
            let local = if offset.abs() >= HALF_PIXEL_LIMIT as f32 {
                let pixel = point[axis].floor();
                (pixel as i64 - i64::from(starts[axis])).rem_euclid(i64::from(sizes[axis])) as f32
                    + (point[axis] - pixel)
            } else {
                offset.rem_euclid(size)
            };
            let weight = (1.0 - local.min(size - local) / width).max(0.0);
            let weight = weight * weight * (3.0 - 2.0 * weight);
            if weight == 0.0 {
                continue;
            }
            let mut left = point;
            let mut right = point;
            left[axis] -= radius;
            right[axis] += radius;
            let left = self.bilinear(left, read);
            let right = self.bilinear(right, read);
            for i in 0..4 {
                pixel[i] += ((left[i] + right[i]) * 0.5 - pixel[i]) * (0.5 * weight);
            }
        }
        pixel
    }

    fn bilinear(self, point: [f32; 2], read: &impl Fn(i32, i32) -> Pixel) -> Pixel {
        interpolate(point, |x, y| {
            let ix = self.map(x, self.bounds.left, self.bounds.right);
            let iy = self.map(y, self.bounds.top, self.bounds.bottom);
            match (ix, iy) {
                (Some(ix), Some(iy)) => read(ix, iy),
                _ => [0.0; 4],
            }
        })
    }

    fn map(self, value: i64, start: i32, end: i32) -> Option<i32> {
        let (start, end) = (i64::from(start), i64::from(end));
        if (start..end).contains(&value) {
            return Some(value as i32);
        }
        let size = end - start;
        let i = value - start;
        if size <= 0 {
            return None;
        }
        let mapped = match self.edge {
            0 => {
                let i = i.rem_euclid(size * 2);
                if i < size { i } else { size * 2 - i - 1 }
            }
            1 => i.rem_euclid(size),
            2 => i.clamp(0, size - 1),
            _ => return None,
        };
        Some((start + mapped) as i32)
    }
}

fn blur_axis(point: [f32; 2], axis: [f32; 2], read: impl Fn([f32; 2]) -> Pixel) -> Pixel {
    let length = axis[0].hypot(axis[1]);
    if length == 0.0 {
        return read(point);
    }
    let steps = length.ceil() as i32;
    let step = length.recip();
    let mut pixel = [0.0; 4];
    let mut total = 0.0;
    for i in -steps..=steps {
        let distance = (i as f32 * step).clamp(-1.0, 1.0);
        let weight = (length + 1.0 - i.abs() as f32).min(1.0);
        let sample = read([point[0] + axis[0] * distance, point[1] + axis[1] * distance]);
        for channel in 0..4 {
            pixel[channel] += sample[channel] * weight;
        }
        total += weight;
    }
    pixel.map(|channel| channel / total)
}

fn blend_pixels(left: Pixel, right: Pixel, amount: f32) -> Pixel {
    std::array::from_fn(|i| left[i] + (right[i] - left[i]) * amount)
}

fn interpolate(point: [f32; 2], at: impl Fn(i64, i64) -> Pixel) -> Pixel {
    let [x, y] = point.map(|value| value - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (u, v) = (x - x0, y - y0);
    let (x, y) = (x0 as i64, y0 as i64);
    let a = at(x, y);
    if u == 0.0 && v == 0.0 {
        return a;
    }
    let b = at(x.saturating_add(1), y);
    let c = at(x, y.saturating_add(1));
    let d = at(x.saturating_add(1), y.saturating_add(1));
    std::array::from_fn(|i| {
        let left = a[i] + (c[i] - a[i]) * v;
        let right = b[i] + (d[i] - b[i]) * v;
        left + (right - left) * u
    })
}
