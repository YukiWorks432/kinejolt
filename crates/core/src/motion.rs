use crate::{Edge, FramePlan, Rect};
use crate::{RenderPlan, Transform};

const SLIDE_X_LANE: u32 = 0;
const SCALE_LANE: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Wiggle,
    Burst,
    Hold,
    Spike,
    Static,
}

/// 1分あたりの拍数を、指定した拍間隔あたりの周波数（Hz）に換算する。
/// 拍間隔の分子と分母には正の整数を渡す。
pub fn frequency_from_bpm(bpm: f64, beat_numerator: u8, beat_denominator: u8) -> f64 {
    bpm * f64::from(beat_denominator) / (60.0 * f64::from(beat_numerator))
}

/// 拍グリッドの基準時刻と、共通イベントの開始を拍に揃えるか。
#[derive(Clone, Copy, Debug)]
pub struct BeatTiming {
    pub origin_seconds: f64,
    pub on_beat: bool,
}

/// 強さは 1.0 が 100%。確率などの比率は 0.0〜1.0。時刻は秒、速度は Hz。
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub mode: Mode,
    pub amount: f32,
    pub frequency: f64,
    pub beat: Option<BeatTiming>,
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
            beat: None,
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
    pub amount: f32,
    pub rate: f32,
    pub seed_offset: i32,
    pub value: T,
}

impl<T> Operator<T> {
    pub const fn new(value: T) -> Self {
        Self {
            amount: 1.0,
            rate: 1.0,
            seed_offset: 0,
            value,
        }
    }

    fn signal(&self, motion: Motion, seconds: f64, lane: u32, active: bool) -> f32 {
        let amount = motion.amount * self.amount;
        if active && amount != 0.0 {
            amount * motion.signal(seconds, self.rate, self.seed_offset, lane)
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SpatialRgb {
    /// 倍率は 1.0 が等倍。中心は元画像に対する割合。
    pub scale: [f32; 3],
    pub center: [f32; 2],
    /// チャンネル別の移動距離（px）と角度（度）。
    pub shift: [f32; 3],
    pub direction: f32,
    pub follow: f32,
}

// f32 に変換した割合が中立値から数 ULP ずれた場合にも処理を省く。
fn neutral(value: f32) -> f32 {
    if value.abs() <= 4.0 * f32::EPSILON {
        0.0
    } else {
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SlideDistance {
    Pixels([f32; 2]),
    Fraction([f32; 2]),
}

#[derive(Clone, Copy, Debug)]
pub struct Slide {
    pub distance: SlideDistance,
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
    fn offset(self, reference_size: [f32; 2], preview: [f32; 2]) -> [f32; 2] {
        let slide = self.slide.value;
        let level = self.motion.amount * self.slide.amount;
        // 角度と分散はプレビュー縮小前のピクセル座標で適用する。
        let pixels = match slide.distance {
            SlideDistance::Pixels(pixels) => pixels,
            SlideDistance::Fraction([x, y]) => [x * reference_size[0], y * reference_size[1]],
        }
        .map(neutral);
        if level == 0.0 || pixels == [0.0; 2] {
            return [0.0; 2];
        }
        let signal = |lane| {
            self.motion
                .signal(self.seconds, self.slide.rate, self.slide.seed_offset, lane)
        };
        let spread = if self.motion.mode != Mode::Static && slide.spread != 0.0 {
            slide.spread * signal(7)
        } else {
            0.0
        };
        let x = pixels[0] * level * signal(SLIDE_X_LANE);
        let y = pixels[1] * level * signal(1);
        let (sin, cos) = (slide.direction + spread).to_radians().sin_cos();
        [
            neutral((cos * x - sin * y) * preview[0]),
            neutral((sin * x + cos * y) * preview[1]),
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
    /// 不足する拡大のうち、適用する割合。1.0 で全画面を覆う。
    pub auto_zoom: f32,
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
                distance: SlideDistance::Pixels([0.0; 2]),
                direction: 0.0,
                spread: 0.0,
            }),
            auto_zoom: 0.0,
            rotation: Operator::new(Rotation {
                degrees: 0.0,
                center: [0.5; 2],
            }),
            scale: Operator::new(Scale {
                grow: 0.0,
                shrink: 0.0,
                center: [0.5; 2],
            }),
            rgb: Operator::new(SpatialRgb {
                scale: [1.0; 3],
                center: [0.5; 2],
                shift: [0.0; 3],
                direction: 0.0,
                follow: 0.0,
            }),
            blur: Operator::new(Blur {
                radius: 0.0,
                direction: 0.0,
                aspect: 1.0,
            }),
            exposure: Operator::new(Exposure {
                ev: 0.0,
                direction: ExposureDirection::Both,
            }),
            edge: Edge::Unfold,
            seam_blur: 0.0,
            seam_width: 12.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Shutter {
    pub angle: f64,
    pub phase: f64,
    pub samples: u32,
}

impl Shutter {
    pub const MAX_SAMPLES: u32 = 32;

    /// 引数と戻り値は同じ単位。逆再生ではフレーム間隔も負になる。
    pub fn offsets(self, frame_step: f64) -> impl Iterator<Item = f64> {
        let count = if self.angle > 0.0 && frame_step != 0.0 {
            self.samples
        } else {
            0
        };
        (0..count).map(move |index| {
            let fraction = (f64::from(index) + 0.5) / f64::from(self.samples);
            (self.phase + self.angle * fraction) * frame_step / 360.0
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TransformSample {
    pub seconds: f64,
    pub motion: Motion,
    pub slide: Operator<Slide>,
    /// 不足する拡大のうち、適用する割合。1.0 で全画面を覆う。
    pub auto_zoom: f32,
    pub rotation: Operator<Rotation>,
    pub scale: Operator<Scale>,
}

impl TransformSample {
    fn prepare(self, bounds: Rect, slide_reference_size: [f32; 2], preview: [f32; 2]) -> Transform {
        let motion = self.motion;
        let degrees = neutral(self.rotation.value.degrees);
        let rotation = degrees
            * self
                .rotation
                .signal(motion, self.seconds, 2, degrees != 0.0);
        let radians = neutral(rotation % 360.0).to_radians();

        let scale = self.scale.value;
        let grow = neutral(scale.grow);
        let shrink = neutral(scale.shrink);
        let scale_signal = self.scale.signal(
            motion,
            self.seconds,
            SCALE_LANE,
            grow != 0.0 || shrink != 0.0,
        );
        let scale_range = if motion.mode == Mode::Static {
            grow - shrink
        } else if scale_signal >= 0.0 {
            grow
        } else {
            shrink
        };
        let inverse_zoom = (1.0 + neutral(scale_range * scale_signal))
            .max(0.01)
            .recip();

        let (rot_sin, rot_cos) = radians.sin_cos();
        let sin_x = rot_sin * preview[0] / preview[1];
        let sin_y = rot_sin * preview[1] / preview[0];
        let [rx, ry] = position(bounds, self.rotation.value.center);
        let [sx, sy] = position(bounds, scale.center);

        let slide = SlideSample {
            seconds: self.seconds,
            motion,
            slide: self.slide,
        };
        Transform {
            slide: slide.offset(slide_reference_size, preview),
            inverse_rotation: [
                rot_cos * inverse_zoom,
                sin_x * inverse_zoom,
                sin_y * inverse_zoom,
            ],
            transform_offset: [
                ((1.0 - rot_cos) * rx - sin_x * ry) * inverse_zoom + (1.0 - inverse_zoom) * sx,
                (sin_y * rx + (1.0 - rot_cos) * ry) * inverse_zoom + (1.0 - inverse_zoom) * sy,
            ],
        }
        .with_auto_zoom(bounds, self.auto_zoom)
    }
}

fn position(bounds: Rect, center: [f32; 2]) -> [f32; 2] {
    [
        bounds.left as f32 + bounds.width() as f32 * center[0],
        bounds.top as f32 + bounds.height() as f32 * center[1],
    ]
}

impl Settings {
    /// 描画と同じ水平スライド・拡縮の時間変調を、効果の強さを掛ける前の値で返す。
    pub fn time_signals(&self, seconds: f64) -> [f32; 2] {
        [
            self.motion.signal(
                seconds,
                self.slide.rate,
                self.slide.seed_offset,
                SLIDE_X_LANE,
            ),
            self.motion
                .signal(seconds, self.scale.rate, self.scale.seed_offset, SCALE_LANE),
        ]
    }

    /// 比例や時間方向の準備を一度だけ行い、画素ごとの描画から分離する。
    pub fn prepare(&self, seconds: f64, bounds: Rect, preview: [f32; 2]) -> FramePlan {
        self.prepare_sampled(
            seconds,
            bounds,
            bounds.unscaled_size(preview),
            preview,
            None,
        )
    }

    pub fn follows_slide(&self) -> bool {
        self.follow_amount() != 0.0
    }

    fn follow_amount(&self) -> f32 {
        neutral(self.rgb.value.follow) * self.rgb.amount * self.motion.amount
    }

    pub fn slide_sample(&self, seconds: f64) -> SlideSample {
        SlideSample {
            seconds,
            motion: self.motion,
            slide: self.slide,
        }
    }

    pub fn prepare_frame(
        &self,
        seconds: f64,
        bounds: Rect,
        slide_reference_size: [f32; 2],
        preview: [f32; 2],
        follow_samples: Option<[SlideSample; 2]>,
        shutter_samples: &[TransformSample],
    ) -> RenderPlan {
        let frame = self.prepare_sampled(
            seconds,
            bounds,
            slide_reference_size,
            preview,
            follow_samples,
        );
        RenderPlan::new(
            frame,
            shutter_samples
                .iter()
                .map(|sample| sample.prepare(bounds, slide_reference_size, preview))
                .collect(),
        )
    }

    pub fn prepare_sampled(
        &self,
        seconds: f64,
        bounds: Rect,
        slide_reference_size: [f32; 2],
        preview: [f32; 2],
        follow_samples: Option<[SlideSample; 2]>,
    ) -> FramePlan {
        let motion = self.motion;
        let transform = TransformSample {
            seconds,
            motion,
            slide: self.slide,
            auto_zoom: self.auto_zoom,
            rotation: self.rotation,
            scale: self.scale,
        }
        .prepare(bounds, slide_reference_size, preview);
        let rgb = self.rgb.value;
        let scales = rgb.scale.map(|value| neutral(value - 1.0));
        let distances = rgb.shift.map(neutral);
        let rgb_signal = self.rgb.signal(
            motion,
            seconds,
            4,
            scales != [0.0; 3] || distances != [0.0; 3],
        );
        let (sin, cos) = rgb.direction.to_radians().sin_cos();
        // スライドの前後の位置を比較し、時間モードとキーフレームの両方による速度を測る。
        let follow_amount = self.follow_amount();
        let follow = if follow_amount == 0.0 {
            [0.0; 2]
        } else {
            let [before, after] = follow_samples.unwrap_or_else(|| {
                [
                    seconds - FOLLOW_SAMPLE_SECONDS,
                    seconds + FOLLOW_SAMPLE_SECONDS,
                ]
                .map(|time| self.slide_sample(time))
            });
            let elapsed = after.seconds - before.seconds;
            let factor = follow_amount * (1.0 / (30.0 * elapsed)) as f32;
            let a = before.offset(slide_reference_size, preview);
            let b = after.offset(slide_reference_size, preview);
            [(b[0] - a[0]) * factor, (b[1] - a[1]) * factor]
        };
        let radius = neutral(self.blur.value.radius);
        let blur = neutral(radius * self.blur.signal(motion, seconds, 5, radius != 0.0).abs());
        let (blur_sin, blur_cos) = self.blur.value.direction.to_radians().sin_cos();
        let blur_cross = blur * self.blur.value.aspect;

        let ev = neutral(self.exposure.value.ev);
        let ev = neutral(ev * self.exposure.signal(motion, seconds, 6, ev != 0.0));
        let ev = match self.exposure.value.direction {
            ExposureDirection::Both => ev,
            ExposureDirection::Brighten => ev.abs(),
            ExposureDirection::Darken => -ev.abs(),
        };
        FramePlan {
            bounds,
            edge: self.edge as u32,
            slide: transform.slide,
            inverse_rotation: transform.inverse_rotation,
            transform_offset: transform.transform_offset,
            rgb_center: position(bounds, rgb.center),
            rgb_inverse_scale: scales
                .map(|scale| (1.0 + neutral(scale * rgb_signal)).max(0.01).recip()),
            rgb_offset_x: std::array::from_fn(|i| {
                neutral(distances[i] * cos * preview[0] * rgb_signal + follow[0] * (i as f32 - 1.0))
            }),
            rgb_offset_y: std::array::from_fn(|i| {
                neutral(distances[i] * sin * preview[1] * rgb_signal + follow[1] * (i as f32 - 1.0))
            }),
            blur: [
                blur * blur_cos * preview[0],
                blur * blur_sin * preview[1],
                -blur_cross * blur_sin * preview[0],
                blur_cross * blur_cos * preview[1],
            ],
            seam_blur: preview.map(|factor| neutral(self.seam_blur * motion.amount * factor)),
            seam_width: preview.map(|factor| self.seam_width * factor),
            exposure: ev.exp2(),
        }
    }
}

impl Motion {
    /// 入力シードの全ビットを保ち、レイヤーとエフェクトの順を別々に混ぜる。
    pub fn seed_by_index(seed: i32, layer: u32, effect: u32) -> i32 {
        let indices = (u64::from(layer) << 32) | u64::from(effect);
        ((mix_bits(indices) >> 32) as u32 ^ seed as u32) as i32
    }

    /// 1回のイベントの中で、開始を0、終了を1とした包絡線。範囲外は None。
    pub fn event_envelope(self, position: f32) -> Option<f32> {
        if !(0.0..1.0).contains(&position) {
            return None;
        }
        let ramp = |position: f32, length: f32| {
            if length == 0.0 {
                1.0
            } else {
                smooth((position / length).min(1.0))
            }
        };
        Some(match self.mode {
            Mode::Hold => 1.0,
            Mode::Burst => ramp(position, self.attack) * ramp(1.0 - position, self.decay),
            Mode::Spike => {
                let end = mix(0.15, 1.0, self.decay);
                ramp(position, self.attack * 0.25) * (1.0 - position / end).max(0.0).powi(2)
            }
            Mode::Static | Mode::Wiggle => return None,
        })
    }

    fn signal(self, seconds: f64, rate: f32, seed_offset: i32, lane: u32) -> f32 {
        if self.mode == Mode::Static {
            return 1.0;
        }
        let origin = self.beat.map_or(0.0, |beat| beat.origin_seconds);
        let phase = (seconds - origin) * self.frequency;
        let on_beat = self.beat.is_some_and(|beat| beat.on_beat);
        let seed = self.seed as u32;
        let lane_seed = seed
            .wrapping_add(seed_offset as u32)
            .wrapping_add(lane.wrapping_mul(0x9e37_79b9));
        let evaluate = |phase, timing_seed, on_beat| {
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
                let delay = if on_beat {
                    0.0
                } else {
                    (1.0 - self.duration)
                        * self.randomness
                        * random(tick, timing_seed ^ 0x517c_c1b7)
                };
                let position = ((phase - phase.floor()) as f32 - delay) / self.duration;
                self.event_envelope(position)
                    .map_or(0.0, |envelope| self.amplitude(tick, lane_seed) * envelope)
            }
        };
        let shared = || {
            let mut phase = phase;
            if on_beat && self.mode != Mode::Wiggle {
                // 小数秒の丸めで拍の境界をわずかに下回る場合は、拍上として扱う。
                let tick = phase.round();
                let error = 4.0 * f64::EPSILON * seconds.abs().max(origin.abs()) * self.frequency;
                if (phase - tick).abs() <= error {
                    phase = tick;
                }
            }
            evaluate(phase, seed, on_beat)
        };
        if self.sync == 1.0 {
            shared()
        } else {
            let offset = f64::from(random(0, lane_seed));
            let independent = evaluate(phase * f64::from(rate) + offset, lane_seed, false);
            if self.sync == 0.0 {
                independent
            } else {
                mix(independent, shared(), self.sync)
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
    let value = (tick as u64).wrapping_add(u64::from(seed) << 32);
    (mix_bits(value) >> 40) as f32 / 16_777_216.0
}

fn mix_bits(input: u64) -> u64 {
    let mut value = input.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn mix(left: f32, right: f32, amount: f32) -> f32 {
    left + (right - left) * amount
}

fn smooth(value: f32) -> f32 {
    value * value * (3.0 - 2.0 * value)
}
