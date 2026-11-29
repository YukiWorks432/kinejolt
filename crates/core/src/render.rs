pub type Pixel = [f32; 4];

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
    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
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
        self.slide == [0.0; 2]
            && self.inverse_rotation == [1.0, 0.0, 0.0]
            && !self.separated()
            && self.blur == [0.0; 4]
            && !self.has_seam_blur()
            && self.exposure == 1.0
    }

    /// 入力と出力の RGB は乗算済み。HDR の負値や 1 を超える値を保持する。
    pub fn pixel(self, x: i32, y: i32, read: impl Fn(i32, i32) -> Pixel) -> Pixel {
        if self.identity() {
            return read(x, y);
        }
        let dx = x as f32 + 0.5 - self.slide[0];
        let dy = y as f32 + 0.5 - self.slide[1];
        let [cos, sin_x, sin_y] = self.inverse_rotation;
        let point = [
            self.transform_offset[0] + cos * dx + sin_x * dy,
            self.transform_offset[1] - sin_y * dx + cos * dy,
        ];
        if self.separated() {
            let mut pixel = [0.0_f32; 4];
            // 最大アルファにそろえ、各色の移動で広がった半透明の輪郭も保持する。
            for i in 0..3 {
                let p = [
                    self.rgb_center[0]
                        + (point[0] - self.rgb_center[0] - self.rgb_offset_x[i])
                            * self.rgb_inverse_scale[i],
                    self.rgb_center[1]
                        + (point[1] - self.rgb_center[1] - self.rgb_offset_y[i])
                            * self.rgb_inverse_scale[i],
                ];
                let sample = self.filtered(p, &read);
                pixel[i] = sample[i] * self.exposure;
                pixel[3] = pixel[3].max(sample[3]);
            }
            pixel
        } else {
            let mut pixel = self.filtered(point, &read);
            for channel in &mut pixel[..3] {
                *channel *= self.exposure;
            }
            pixel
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

    fn filtered(self, point: [f32; 2], read: &impl Fn(i32, i32) -> Pixel) -> Pixel {
        if self.blur == [0.0; 4] {
            return self.seam(point, read);
        }
        let across = self.blur[0].abs().max(self.blur[1].abs());
        let cross = self.blur[2].abs().max(self.blur[3].abs());
        // アニメーション中も描画が飛ばないよう、半径6～8でサンプル方式を補間する。
        let blend = ((across.max(cross) - 6.0) * 0.5).clamp(0.0, 1.0);
        if blend == 1.0 {
            return self.stratified_blur(point, read);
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
        let wide = self.stratified_blur(point, read);
        std::array::from_fn(|channel| pixel[channel] + (wide[channel] - pixel[channel]) * blend)
    }

    fn stratified_blur(self, point: [f32; 2], read: &impl Fn(i32, i32) -> Pixel) -> Pixel {
        const MAX_RADIUS: i32 = 128;
        const SAMPLES: i32 = 2 * MAX_RADIUS + 1;
        let mut pixel = [0.0; 4];
        for i in -MAX_RADIUS..=MAX_RADIUS {
            // 257 を法とする三乗は一対一で、中心を挟んだサンプルも対になる。
            let j = (i * i * i + MAX_RADIUS).rem_euclid(SAMPLES) - MAX_RADIUS;
            let u = i as f32 / MAX_RADIUS as f32;
            let v = j as f32 / MAX_RADIUS as f32;
            let sample = self.seam(
                [
                    point[0] + u * self.blur[0] + v * self.blur[2],
                    point[1] + u * self.blur[1] + v * self.blur[3],
                ],
                read,
            );
            for channel in 0..4 {
                pixel[channel] += sample[channel];
            }
        }
        pixel.map(|channel| channel / SAMPLES as f32)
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
            let local = (point[axis] - starts[axis] as f32).rem_euclid(size);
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
        let [x, y] = point.map(|value| value - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (u, v) = (x - x0, y - y0);
        let (x, y) = (x0 as i32, y0 as i32);
        let at = |x, y| {
            let ix = self.map(x, self.bounds.left, self.bounds.right);
            let iy = self.map(y, self.bounds.top, self.bounds.bottom);
            match (ix, iy) {
                (Some(ix), Some(iy)) => read(ix, iy),
                _ => [0.0; 4],
            }
        };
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

    fn map(self, value: i32, start: i32, end: i32) -> Option<i32> {
        let size = i64::from(end) - i64::from(start);
        let i = i64::from(value) - i64::from(start);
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
            _ if (0..size).contains(&i) => i,
            _ => return None,
        };
        Some((i64::from(start) + mapped) as i32)
    }
}
