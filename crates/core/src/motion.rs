use crate::{Edge, FramePlan, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Wiggle,
    Burst,
    Hold,
    Spike,
    Static,
}

/// 強さ・確率などの割合は 0.0〜1.0。時刻は秒、速度は Hz。
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub mode: Mode,
    pub amount: f32,
    pub frequency: f32,
    pub duration: f32,
    pub probability: f32,
    pub attack: f32,
    pub decay: f32,
    pub randomness: f32,
    pub minimum: f32,
    pub sync: f32,
    pub octaves: u32,
    pub seed: i32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            mode: Mode::Wiggle,
            amount: 1.0,
            frequency: 3.0,
            duration: 0.6,
            probability: 1.0,
            attack: 0.15,
            decay: 0.45,
            randomness: 0.7,
            minimum: 0.1,
            sync: 0.5,
            octaves: 2,
            seed: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Operator<T> {
    pub enabled: bool,
    pub amount: f32,
    pub rate: f32,
    pub seed_offset: i32,
    pub value: T,
}

impl<T> Operator<T> {
    pub const fn new(value: T) -> Self {
        Self {
            enabled: false,
            amount: 1.0,
            rate: 1.0,
            seed_offset: 0,
            value,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SpatialRgb {
    /// 倍率は 1.0 が等倍。中心は元画像に対する割合。
    pub scale: Option<([f32; 3], [f32; 2])>,
    /// チャンネル別の移動距離（px）と角度（度）。
    pub shift: Option<([f32; 3], f32)>,
    pub follow: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Slide {
    pub pixels: [f32; 2],
    pub direction: f32,
    pub spread: f32,
}

pub const FOLLOW_SAMPLE_SECONDS: f64 = 1.0 / 240.0;

#[derive(Clone, Copy, Debug)]
pub struct SlideSample {
    pub seconds: f64,
    pub motion: Motion,
    pub slide: Operator<Slide>,
}

impl SlideSample {
    fn offset(self, preview: [f32; 2]) -> [f32; 2] {
        let slide = self.slide.value;
        let level = if self.slide.enabled {
            self.motion.amount * self.slide.amount
        } else {
            0.0
        };
        let signal = |lane| {
            self.motion
                .signal(self.seconds, self.slide.rate, self.slide.seed_offset, lane)
        };
        let spread = if self.motion.mode != Mode::Static && slide.spread != 0.0 {
            slide.spread * signal(7)
        } else {
            0.0
        };
        let x = slide.pixels[0] * level * signal(0);
        let y = slide.pixels[1] * level * signal(1);
        let (sin, cos) = (slide.direction + spread).to_radians().sin_cos();
        [
            (cos * x - sin * y) * preview[0],
            (sin * x + cos * y) * preview[1],
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rotation {
    pub degrees: f32,
    pub center: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub grow: f32,
    pub shrink: f32,
    pub center: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Blur {
    pub radius: f32,
    pub direction: f32,
    pub aspect: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub enum ExposureDirection {
    #[default]
    Both,
    Brighten,
    Darken,
}

#[derive(Clone, Copy, Debug)]
pub struct Exposure {
    pub ev: f32,
    pub direction: ExposureDirection,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub motion: Motion,
    pub slide: Operator<Slide>,
    pub rotation: Operator<Rotation>,
    pub scale: Operator<Scale>,
    pub rgb: Operator<SpatialRgb>,
    pub blur: Operator<Blur>,
    pub exposure: Operator<Exposure>,
    pub edge: Edge,
    pub seam_blur: f32,
    pub seam_width: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            motion: Motion::default(),
            slide: Operator::new(Slide {
                pixels: [36.0, 22.0],
                direction: 0.0,
                spread: 0.0,
            }),
            rotation: Operator::new(Rotation {
                degrees: 6.0,
                center: [0.5; 2],
            }),
            scale: Operator::new(Scale {
                grow: 0.15,
                shrink: 0.0,
                center: [0.5; 2],
            }),
            rgb: Operator::new(SpatialRgb {
                scale: None,
                shift: None,
                follow: None,
            }),
            blur: Operator::new(Blur {
                radius: 6.0,
                direction: 0.0,
                aspect: 1.0,
            }),
            exposure: Operator::new(Exposure {
                ev: 0.5,
                direction: ExposureDirection::Both,
            }),
            edge: Edge::Unfold,
            seam_blur: 0.0,
            seam_width: 12.0,
        }
    }
}

impl Settings {
    pub fn preset(index: usize) -> Option<Self> {
        let mut settings = Self::default();
        let mut motion = Motion::default();
        let mut operators = [false; 6];
        match index {
            0 => {
                operators[0] = true;
                operators[1] = true;
                settings.slide.value.pixels = [20.0, 14.0];
                settings.rotation.value.degrees = 2.5;
            }
            1 => {
                motion.mode = Mode::Burst;
                operators = [true, true, true, false, true, false];
                settings.scale.value.shrink = 0.15;
            }
            2 => {
                motion.mode = Mode::Spike;
                motion.frequency = 2.0;
                operators[2] = true;
                operators[3] = true;
                settings.scale.value.grow = 0.35;
                settings.rgb.value.scale = Some(([1.06, 1.0, 0.96], [0.5, 0.5]));
            }
            3 => {
                motion.mode = Mode::Hold;
                operators[0] = true;
                operators[3] = true;
                settings.rgb.value.shift = Some(([-16.0, 0.0, 16.0], 0.0));
            }
            4 => {
                motion.mode = Mode::Hold;
                motion.frequency = 8.0;
                motion.duration = 1.0;
                operators[0] = true;
                settings.slide.value.pixels = [2.0, 4.0];
            }
            5 => {
                motion.frequency = 7.0;
                operators[0] = true;
                operators[1] = true;
                settings.slide.value.pixels = [72.0, 54.0];
                settings.rotation.value.degrees = 9.0;
            }
            6 => {
                motion.frequency = 5.0;
                operators[0] = true;
                settings.slide.value.pixels = [2.0, 2.0];
            }
            7 => {
                motion.mode = Mode::Static;
                operators[3] = true;
                settings.rgb.value.scale = Some(([1.015, 1.0, 0.985], [0.5, 0.5]));
            }
            8 => {
                motion.frequency = 0.5;
                operators[2] = true;
                operators[4] = true;
                settings.blur.value.radius = 15.0;
                settings.scale.value.shrink = 0.15;
            }
            9 => {
                motion.mode = Mode::Spike;
                motion.frequency = 5.0;
                operators[5] = true;
                settings.exposure.value.ev = 2.0;
            }
            _ => return None,
        }
        settings.motion = motion;
        [
            settings.slide.enabled,
            settings.rotation.enabled,
            settings.scale.enabled,
            settings.rgb.enabled,
            settings.blur.enabled,
            settings.exposure.enabled,
        ] = operators;
        Some(settings)
    }

    /// 比例や時間方向の準備を一度だけ行い、画素ごとの描画から分離する。
    pub fn prepare(&self, seconds: f64, bounds: Rect, preview: [f32; 2]) -> FramePlan {
        self.prepare_sampled(seconds, bounds, preview, None)
    }

    pub fn follows_slide(&self) -> bool {
        self.rgb.enabled
            && self.rgb.value.follow.is_some_and(|amount| amount != 0.0)
            && self.rgb.amount * self.motion.amount != 0.0
    }

    pub fn slide_sample(&self, seconds: f64) -> SlideSample {
        SlideSample {
            seconds,
            motion: self.motion,
            slide: self.slide,
        }
    }

    pub fn prepare_sampled(
        &self,
        seconds: f64,
        bounds: Rect,
        preview: [f32; 2],
        follow_samples: Option<[SlideSample; 2]>,
    ) -> FramePlan {
        let motion = self.motion;
        let strength =
            |enabled: bool, amount: f32| if enabled { motion.amount * amount } else { 0.0 };
        let op = |enabled, amount, rate, seed, lane| {
            strength(enabled, amount) * motion.signal(seconds, rate, seed, lane)
        };
        let radians = (self.rotation.value.degrees
            * op(
                self.rotation.enabled,
                self.rotation.amount,
                self.rotation.rate,
                self.rotation.seed_offset,
                2,
            ))
        .to_radians();
        let scale_signal = op(
            self.scale.enabled,
            self.scale.amount,
            self.scale.rate,
            self.scale.seed_offset,
            3,
        );
        let scale = self.scale.value;
        let scale_range = if motion.mode == Mode::Static {
            scale.grow - scale.shrink
        } else if scale_signal >= 0.0 {
            scale.grow
        } else {
            scale.shrink
        };
        let inverse_zoom = (1.0 + scale_range * scale_signal).max(0.01).recip();
        let rgb = op(
            self.rgb.enabled,
            self.rgb.amount,
            self.rgb.rate,
            self.rgb.seed_offset,
            4,
        );
        let (scales, center) = self.rgb.value.scale.unwrap_or(([1.0; 3], [0.5; 2]));
        let (distances, angle) = self.rgb.value.shift.unwrap_or(([0.0; 3], 0.0));
        let (sin, cos) = angle.to_radians().sin_cos();
        // スライドの前後の位置を比較し、時間モードとキーフレームの両方による速度を測る。
        let follow = self
            .rgb
            .value
            .follow
            .filter(|_| self.follows_slide())
            .map_or([0.0; 2], |amount| {
                let [before, after] = follow_samples.unwrap_or_else(|| {
                    [
                        seconds - FOLLOW_SAMPLE_SECONDS,
                        seconds + FOLLOW_SAMPLE_SECONDS,
                    ]
                    .map(|time| self.slide_sample(time))
                });
                let elapsed = after.seconds - before.seconds;
                let scale = (1.0 / (30.0 * elapsed)) as f32
                    * amount
                    * strength(self.rgb.enabled, self.rgb.amount);
                let a = before.offset(preview);
                let b = after.offset(preview);
                [(b[0] - a[0]) * scale, (b[1] - a[1]) * scale]
            });
        let (rot_sin, rot_cos) = radians.sin_cos();
        let sin_x = rot_sin * preview[0] / preview[1];
        let sin_y = rot_sin * preview[1] / preview[0];
        let position = |center: [f32; 2]| {
            [
                bounds.left as f32 + bounds.width() as f32 * center[0],
                bounds.top as f32 + bounds.height() as f32 * center[1],
            ]
        };
        let [rx, ry] = position(self.rotation.value.center);
        let [sx, sy] = position(scale.center);
        let transform_offset = [
            ((1.0 - rot_cos) * rx - sin_x * ry) * inverse_zoom + (1.0 - inverse_zoom) * sx,
            (sin_y * rx + (1.0 - rot_cos) * ry) * inverse_zoom + (1.0 - inverse_zoom) * sy,
        ];
        let blur = self.blur.value.radius
            * op(
                self.blur.enabled,
                self.blur.amount,
                self.blur.rate,
                self.blur.seed_offset,
                5,
            )
            .abs();
        let (blur_sin, blur_cos) = self.blur.value.direction.to_radians().sin_cos();
        let blur_cross = blur * self.blur.value.aspect;
        let exposure_signal = op(
            self.exposure.enabled,
            self.exposure.amount,
            self.exposure.rate,
            self.exposure.seed_offset,
            6,
        );
        let ev = match self.exposure.value.direction {
            ExposureDirection::Both => self.exposure.value.ev * exposure_signal,
            ExposureDirection::Brighten => (self.exposure.value.ev * exposure_signal).abs(),
            ExposureDirection::Darken => -(self.exposure.value.ev * exposure_signal).abs(),
        };
        FramePlan {
            bounds,
            edge: self.edge as u32,
            slide: self.slide_sample(seconds).offset(preview),
            inverse_rotation: [
                rot_cos * inverse_zoom,
                sin_x * inverse_zoom,
                sin_y * inverse_zoom,
            ],
            transform_offset,
            rgb_center: position(center),
            rgb_inverse_scale: scales.map(|scale| (1.0 + (scale - 1.0) * rgb).max(0.01).recip()),
            rgb_offset_x: std::array::from_fn(|i| {
                distances[i] * cos * preview[0] * rgb + follow[0] * (i as f32 - 1.0)
            }),
            rgb_offset_y: std::array::from_fn(|i| {
                distances[i] * sin * preview[1] * rgb + follow[1] * (i as f32 - 1.0)
            }),
            blur: [
                blur * blur_cos * preview[0],
                blur * blur_sin * preview[1],
                -blur_cross * blur_sin * preview[0],
                blur_cross * blur_cos * preview[1],
            ],
            seam_blur: preview.map(|factor| self.seam_blur * motion.amount * factor),
            seam_width: preview.map(|factor| self.seam_width * factor),
            exposure: ev.exp2(),
        }
    }
}

impl Motion {
    fn signal(self, seconds: f64, rate: f32, seed_offset: i32, lane: u32) -> f32 {
        if self.mode == Mode::Static {
            return 1.0;
        }
        let phase = seconds * f64::from(self.frequency);
        let seed = self.seed as u32;
        let lane_seed = seed
            .wrapping_add(seed_offset as u32)
            .wrapping_add(lane.wrapping_mul(0x9e37_79b9));
        let evaluate = |phase, timing_seed| {
            if self.mode == Mode::Wiggle {
                let mut result = 0.0;
                let mut weight = 1.0;
                let mut weights = 0.0;
                let mut phase: f64 = phase;
                for octave in 0..self.octaves.clamp(1, 4) {
                    let tick = phase.floor() as i64;
                    let position = (phase - phase.floor()) as f32;
                    let amplitude = |tick| self.amplitude(tick, lane_seed.wrapping_add(octave));
                    result += weight
                        * mix(
                            amplitude(tick),
                            amplitude(tick.wrapping_add(1)),
                            smooth(position),
                        );
                    weights += weight;
                    phase *= 2.0;
                    weight *= 0.5;
                }
                result / weights
            } else {
                let phase: f64 = phase;
                let tick = phase.floor() as i64;
                if self.probability == 0.0 || random(tick, timing_seed) > self.probability {
                    return 0.0;
                }
                let delay = (1.0 - self.duration)
                    * self.randomness
                    * random(tick, timing_seed ^ 0x517c_c1b7);
                let position = ((phase - phase.floor()) as f32 - delay) / self.duration;
                if !(0.0..1.0).contains(&position) {
                    return 0.0;
                }
                let ramp = |position: f32, length: f32| {
                    if length == 0.0 {
                        1.0
                    } else {
                        smooth((position / length).min(1.0))
                    }
                };
                let envelope = match self.mode {
                    Mode::Hold => 1.0,
                    Mode::Burst => ramp(position, self.attack) * ramp(1.0 - position, self.decay),
                    Mode::Spike => {
                        let end = mix(0.15, 1.0, self.decay);
                        ramp(position, self.attack * 0.25) * (1.0 - position / end).max(0.0).powi(2)
                    }
                    _ => unreachable!(),
                };
                self.amplitude(tick, lane_seed) * envelope
            }
        };
        if self.sync == 1.0 {
            evaluate(phase, seed)
        } else {
            let offset = f64::from(random(0, lane_seed));
            let independent = evaluate(phase * f64::from(rate) + offset, lane_seed);
            if self.sync == 0.0 {
                independent
            } else {
                mix(independent, evaluate(phase, seed), self.sync)
            }
        }
    }

    fn amplitude(self, tick: i64, seed: u32) -> f32 {
        let roll = random(tick, seed ^ 0x85eb_ca6b) * 2.0 - 1.0;
        let value = mix(1.0, mix(self.minimum, 1.0, roll.abs()), self.randomness);
        value.copysign(roll)
    }
}

fn random(tick: i64, seed: u32) -> f32 {
    let mut value = (tick as u64)
        .wrapping_add(u64::from(seed) << 32)
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((value ^ (value >> 31)) >> 40) as f32 / 16_777_216.0
}

fn mix(left: f32, right: f32, amount: f32) -> f32 {
    left + (right - left) * amount
}

fn smooth(value: f32) -> f32 {
    value * value * (3.0 - 2.0 * value)
}
