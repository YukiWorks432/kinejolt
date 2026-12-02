use kinejolt_core::{
    Edge, ExposureDirection, FOLLOW_SAMPLE_SECONDS, FramePlan, Mode, Motion, Pixel, Rect, Settings,
    SlideDistance, SpatialRgb,
};

const BOUNDS: Rect = Rect {
    left: 0,
    top: 0,
    right: 8,
    bottom: 6,
};
const FULL: [f32; 2] = [1.0, 1.0];

fn still() -> Settings {
    let mut settings = Settings::default();
    settings.motion.mode = Mode::Static;
    settings
}

fn close(actual: Pixel, expected: Pixel) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1.0e-6, "{actual} != {expected}");
    }
}

#[test]
fn event_shape_preserves_overlap_and_pulse_limits() {
    let mut motion = Motion {
        mode: Mode::Burst,
        attack: 1.0,
        decay: 1.0,
        ..Motion::default()
    };
    // 中点では立ち上がりと減衰がそれぞれ半分。時間の合計が100%を超えても両方を適用する。
    assert_eq!(motion.event_envelope(0.5), Some(0.25));
    assert_eq!(motion.event_envelope(1.0), None);
    motion.mode = Mode::Hold;
    assert_eq!(motion.event_envelope(0.99), Some(1.0));
    motion.mode = Mode::Spike;
    motion.attack = 0.0;
    motion.decay = 0.0;
    assert_eq!(motion.event_envelope(0.2), Some(0.0));
    motion.mode = Mode::Wiggle;
    assert_eq!(motion.event_envelope(0.5), None);
}

#[test]
fn plotted_signals_match_the_horizontal_shift_and_zoom_in_rendering() {
    let mut settings = Settings::default();
    settings.slide.value.distance = SlideDistance::Pixels([100.0, 0.0]);
    settings.slide.rate = 0.7;
    settings.slide.seed_offset = 9;
    settings.scale.value.grow = 0.5;
    settings.scale.value.shrink = 0.5;
    settings.scale.rate = 2.0;
    settings.scale.seed_offset = -31;
    for sync in [0.0, 0.4, 1.0] {
        settings.motion.sync = sync;
        for seconds in [0.19, 0.59, 1.2] {
            let [slide, scale] = settings.time_signals(seconds);
            let frame = settings.prepare(seconds, BOUNDS, FULL);
            close(
                [slide, scale, 0.0, 0.0],
                [
                    frame.slide[0] / 100.0,
                    (frame.inverse_rotation[0].recip() - 1.0) / 0.5,
                    0.0,
                    0.0,
                ],
            );
        }
    }
}

#[test]
fn zero_amount_preserves_hdr_and_transparency() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([36.0, 22.0]);
    settings.rgb.value.shift = [-8.0, 0.0, 8.0];
    settings.exposure.value.ev = 0.5;
    settings.seam_blur = 3.0;
    settings.motion.amount = 0.0;
    let original = [1.25, -0.25, 0.1, 0.5];
    let result = settings.prepare(0.75, BOUNDS, FULL).pixel(0, 0, |x, y| {
        assert_eq!((x, y), (0, 0));
        original
    });
    assert_eq!(result, original);
}

#[test]
fn amount_and_preview_scale_shift_the_actual_source_coordinate() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([4.0, 2.0]);
    settings.motion.amount = 0.5;
    let scaled = Rect {
        right: 4,
        bottom: 3,
        ..BOUNDS
    };
    let plan = settings.prepare(0.0, scaled, [0.5, 0.5]);
    // ソースは座標を色として返し、Y の半画素移動は線形補間で確認する。
    close(
        plan.pixel(2, 1, |x, y| [x as f32, y as f32, 0.0, 1.0]),
        [1.0, 0.5, 0.0, 1.0],
    );
}

#[test]
fn relative_slide_uses_full_image_before_direction_and_preview_scaling() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Fraction([0.25, -0.125]);
    settings.slide.value.direction = 90.0;
    let tile = Rect {
        left: 3,
        top: 2,
        right: 15,
        bottom: 10,
    };
    for (image_size, preview, expected) in [
        ([32.0, 16.0], FULL, [2.0, 8.0, 0.0, 0.0]),
        ([64.0, 48.0], FULL, [6.0, 16.0, 0.0, 0.0]),
        ([64.0, 48.0], [0.25, 0.5], [1.5, 8.0, 0.0, 0.0]),
    ] {
        let plan = settings.prepare_sampled(0.0, tile, image_size, preview, None);
        close([plan.slide[0], plan.slide[1], 0.0, 0.0], expected);
    }
}

#[test]
fn edges_fold_repeat_extend_or_discard_at_both_sides() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([2.0, 0.0]);
    let read = |x, _| [x as f32, 1.0, 0.0, 1.0];
    for (edge, left, right) in [
        (Edge::Unfold, [1.0, 1.0, 0.0, 1.0], [6.0, 1.0, 0.0, 1.0]),
        (Edge::Repeat, [6.0, 1.0, 0.0, 1.0], [1.0, 1.0, 0.0, 1.0]),
        (Edge::Clamp, [0.0, 1.0, 0.0, 1.0], [7.0, 1.0, 0.0, 1.0]),
        (Edge::Transparent, [0.0; 4], [0.0; 4]),
    ] {
        settings.edge = edge;
        settings.slide.value.distance = SlideDistance::Pixels([2.0, 0.0]);
        close(settings.prepare(0.0, BOUNDS, FULL).pixel(0, 2, read), left);
        settings.slide.value.distance = SlideDistance::Pixels([-2.0, 0.0]);
        close(settings.prepare(0.0, BOUNDS, FULL).pixel(7, 2, read), right);
    }
}

#[test]
fn seam_blur_softens_repeat_boundary_and_preserves_far_pixels() {
    let mut settings = still();
    settings.edge = Edge::Repeat;
    settings.seam_width = 1.0;
    let read = |x, _| [(x >= 4) as u8 as f32, 0.0, 0.0, 1.0];
    let original = settings.prepare(0.0, BOUNDS, FULL);
    settings.seam_blur = 2.0;
    let blurred = settings.prepare(0.0, BOUNDS, FULL);
    assert!(blurred.pixel(0, 3, read)[0] > original.pixel(0, 3, read)[0]);
    assert!(blurred.pixel(7, 3, read)[0] < original.pixel(7, 3, read)[0]);
    assert_eq!(blurred.pixel(3, 3, read), original.pixel(3, 3, read));
}

#[test]
fn exposure_preserves_negative_hdr_and_alpha() {
    let mut settings = still();
    settings.exposure.value.ev = 1.0;
    let plan = settings.prepare(0.0, BOUNDS, FULL);
    close(
        plan.pixel(4, 2, |_, _| [1.5, -0.5, 0.25, 0.4]),
        [3.0, -1.0, 0.5, 0.4],
    );
}

#[test]
fn slide_direction_turns_the_axes_before_preview_scaling() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([2.0, 0.0]);
    settings.slide.value.direction = 90.0;
    let read = |x, y| [x as f32, y as f32, 0.0, 1.0];
    close(
        settings.prepare(0.0, BOUNDS, [0.5, 1.0]).pixel(3, 3, read),
        [3.0, 1.0, 0.0, 1.0],
    );
    settings.motion.mode = Mode::Wiggle;
    settings.slide.value.direction = 0.0;
    assert!((0..16).all(|frame| {
        settings
            .prepare(f64::from(frame) / 30.0, BOUNDS, FULL)
            .slide[1]
            == 0.0
    }));
    settings.slide.value.spread = 45.0;
    assert!((0..16).any(|frame| {
        settings
            .prepare(f64::from(frame) / 30.0, BOUNDS, FULL)
            .slide[1]
            .abs()
            > 0.1
    }));
}

#[test]
fn rotation_and_scale_use_separate_pivots() {
    let mut settings = still();
    settings.rotation.value.degrees = 90.0;
    settings.rotation.value.center = [2.5 / 8.0, 2.5 / 6.0];
    settings.scale.value.grow = 1.0;
    settings.scale.value.center = [0.5 / 8.0, 0.5 / 6.0];
    let read = |x, y| [x as f32, y as f32, 0.0, 1.0];
    close(
        settings.prepare(0.0, BOUNDS, FULL).pixel(2, 3, read),
        [1.5, 1.0, 0.0, 1.0],
    );
    settings.rotation.value.degrees = 0.0;
    settings.scale.value.grow = 0.0;
    settings.scale.value.shrink = 0.5;
    close(
        settings.prepare(0.0, BOUNDS, FULL).pixel(2, 2, read),
        [4.0, 4.0, 0.0, 1.0],
    );
}

#[test]
fn blur_direction_and_aspect_control_the_impulse_spread() {
    let mut settings = still();
    settings.blur.value.radius = 1.0;
    settings.blur.value.direction = 90.0;
    settings.blur.value.aspect = 0.0;
    let read = |x, y| [f32::from((x, y) == (3, 3)), 0.0, 0.0, 1.0];
    let vertical = settings.prepare(0.0, BOUNDS, FULL);
    close(vertical.pixel(3, 2, read), [0.25, 0.0, 0.0, 1.0]);
    close(vertical.pixel(2, 3, read), [0.0, 0.0, 0.0, 1.0]);
    settings.blur.value.aspect = 1.0;
    close(
        settings.prepare(0.0, BOUNDS, FULL).pixel(2, 3, read),
        [0.125, 0.0, 0.0, 1.0],
    );
}

#[test]
fn blur_spreads_a_thin_source_through_intermediate_pixels() {
    let mut settings = still();
    settings.blur.value.radius = 4.0;
    settings.blur.value.aspect = 0.0;
    let bounds = Rect {
        right: 13,
        bottom: 13,
        ..BOUNDS
    };
    let impulse = |x, y| [f32::from((x, y) == (6, 6)), 0.0, 0.0, 1.0];
    let horizontal = settings.prepare(0.0, bounds, FULL);
    for x in 2..=10 {
        assert!(horizontal.pixel(x, 6, impulse)[0] > 0.0, "x={x}");
    }
    assert_eq!(horizontal.pixel(1, 6, impulse)[0], 0.0);
    assert_eq!(horizontal.pixel(6, 7, impulse)[0], 0.0);

    settings.blur.value.direction = 90.0;
    settings.blur.value.aspect = 0.5;
    let vertical = settings.prepare(0.0, bounds, FULL);
    assert!(vertical.pixel(6, 9, impulse)[0] > 0.0);
    assert!(vertical.pixel(7, 7, impulse)[0] > 0.0);
    assert_eq!(vertical.pixel(9, 6, impulse)[0], 0.0);
    assert_eq!(vertical.pixel(6, 11, impulse)[0], 0.0);
}

#[test]
fn wide_blur_covers_thin_lines_along_its_axes() {
    let mut settings = still();
    let bounds = Rect {
        right: 265,
        bottom: 265,
        ..BOUNDS
    };
    let center = 132;
    let vertical_line = |x, _| [f32::from(x == center), 0.0, 0.0, 1.0];
    let horizontal_line = |_, y| [f32::from(y == center), 0.0, 0.0, 1.0];
    for radius in [64, 128] {
        for (direction, aspect) in [(0.0, 0.0), (90.0, 0.0), (0.0, 0.5), (90.0, 1.0)] {
            settings.blur.value.radius = radius as f32;
            settings.blur.value.direction = direction;
            settings.blur.value.aspect = aspect;
            let plan = settings.prepare(0.0, bounds, FULL);
            let cross = (radius as f32 * aspect) as i32;
            let [x_radius, y_radius] = if direction == 0.0 {
                [radius, cross]
            } else {
                [cross, radius]
            };
            for x in -x_radius..=x_radius {
                assert!(
                    plan.pixel(center + x, center, vertical_line)[0] > 0.0,
                    "radius={radius} direction={direction} aspect={aspect} x={x}"
                );
            }
            for y in -y_radius..=y_radius {
                assert!(
                    plan.pixel(center, center + y, horizontal_line)[0] > 0.0,
                    "radius={radius} direction={direction} aspect={aspect} y={y}"
                );
            }
            assert!(plan.pixel(center + x_radius + 1, center, vertical_line)[0] < 0.00001);
            assert!(plan.pixel(center, center + y_radius + 1, horizontal_line)[0] < 0.00001);
        }
    }
}

#[test]
fn blur_varies_continuously_at_wide_sampling_boundaries() {
    let mut settings = still();
    let bounds = Rect {
        right: 25,
        bottom: 25,
        ..BOUNDS
    };
    let line = |x, _| [f32::from(x == 12), 0.0, 0.0, 1.0];
    for boundary in [6.0, 8.0] {
        settings.blur.value.radius = boundary - 0.001;
        let below = settings.prepare(0.0, bounds, FULL);
        settings.blur.value.radius = boundary + 0.001;
        let above = settings.prepare(0.0, bounds, FULL);
        for x in 3..=21 {
            assert!((below.pixel(x, 12, line)[0] - above.pixel(x, 12, line)[0]).abs() < 0.001);
        }
    }
}

#[test]
fn oblique_one_axis_blur_stays_on_axis_after_a_subpixel_slide() {
    let mut settings = still();
    settings.edge = Edge::Transparent;
    settings.slide.value.distance = SlideDistance::Pixels([0.5, 0.5]);
    settings.blur.value.radius = 128.0;
    settings.blur.value.direction = 45.0;
    settings.blur.value.aspect = 0.0;
    let bounds = Rect {
        right: 321,
        bottom: 321,
        ..BOUNDS
    };
    let roi = Rect {
        left: 157,
        top: 160,
        right: 164,
        bottom: 161,
    };
    let line = |x, y| [f32::from(x == y), 0.0, 0.0, 1.0];
    let scan = |cross: f32| {
        let mut settings = settings;
        settings.blur.value.aspect = cross / settings.blur.value.radius;
        let plan = settings.prepare(0.0, bounds, FULL);
        let intermediate = blur_intermediate(plan, roi, &line);
        let prepared = intermediate
            .as_ref()
            .map(|(rect, samples)| (*rect, samples.as_slice()));
        std::array::from_fn::<_, 7, _>(|index| {
            plan.pixel_with_blur(roi.left + index as i32, roi.top, line, prepared)[0]
        })
    };
    let on_axis = scan(0.0);
    assert!(on_axis[3] > 0.4);
    assert_eq!(on_axis[1], 0.0);
    assert_eq!(on_axis[5], 0.0);
    for (before, after) in [(0.0, 0.001), (0.999, 1.001), (1.999, 2.001)] {
        for (a, b) in scan(before).into_iter().zip(scan(after)) {
            assert!((a - b).abs() < 0.001, "cross={before}..{after}: {a} != {b}");
        }
    }
}

#[test]
fn oblique_wide_blur_has_no_gaps_in_a_line_or_point_cross_section() {
    let mut settings = still();
    settings.edge = Edge::Transparent;
    settings.blur.value.aspect = 1.0;
    let bounds = Rect {
        right: 401,
        bottom: 401,
        ..BOUNDS
    };
    let center = 200;
    let read = |x, y| {
        [
            f32::from(x == center),
            f32::from(x == center && y == center),
            0.0,
            1.0,
        ]
    };
    for (degrees, radius) in [(45.0_f32, 128.0), (30.0, 64.0)] {
        settings.blur.value.direction = degrees;
        settings.blur.value.radius = radius;
        let plan = settings.prepare(0.0, bounds, FULL);
        let (sin, cos) = degrees.to_radians().sin_cos();
        let line_reach = (radius * (sin + cos)).floor() as i32;
        let point_reach = (radius / cos.max(sin)).floor() as i32;
        let roi = Rect {
            top: center,
            bottom: center + 1,
            ..bounds
        };
        let intermediate = blur_intermediate(plan, roi, &read);
        let prepared = intermediate
            .as_ref()
            .map(|(rect, samples)| (*rect, samples.as_slice()));
        for x in -line_reach + 3..=line_reach - 3 {
            let sample = plan.pixel_with_blur(center + x, center, read, prepared);
            assert!(sample[0] > 0.0, "line, direction={degrees} x={x}");
            if x.abs() < point_reach - 3 {
                assert!(sample[1] > 0.0, "point, direction={degrees} x={x}");
            }
        }
        for side in [-1, 1] {
            let line_out =
                plan.pixel_with_blur(center + side * (line_reach + 4), center, read, prepared);
            let point_out =
                plan.pixel_with_blur(center + side * (point_reach + 4), center, read, prepared);
            assert_eq!(line_out[0], 0.0);
            assert_eq!(point_out[1], 0.0);
        }
    }
}

#[test]
fn wide_blur_intermediate_handles_cropped_coordinates_and_large_inverse_transforms() {
    let mut settings = still();
    settings.blur.value.radius = 10.0;
    settings.blur.value.direction = 45.0;
    settings.blur.value.aspect = 0.7;
    settings.seam_blur = 2.0;
    settings.seam_width = 3.0;
    let bounds = Rect {
        left: 12,
        top: -8,
        right: 43,
        bottom: 24,
    };
    let roi = Rect {
        left: 20,
        top: -2,
        right: 28,
        bottom: 6,
    };
    let read = |x, y| {
        let alpha = if x >= 17 && y >= 0 { 0.5 } else { 0.0 };
        [x as f32 * alpha, y as f32 * alpha, alpha, alpha]
    };
    for edge in [Edge::Unfold, Edge::Repeat, Edge::Clamp, Edge::Transparent] {
        settings.edge = edge;
        let mut plan = settings.prepare(0.0, bounds, FULL);
        plan.slide = [20.0, -10.0];
        plan.inverse_rotation = [0.87, 0.5, 0.5];
        plan.rgb_inverse_scale = [1.1, 60.0, 0.8];
        let (rect, samples) = blur_intermediate(plan, roi, &read).unwrap();
        assert!(rect.width() <= bounds.width() * 2 && rect.height() <= bounds.height() * 2);
        for (x, y) in [(20, -2), (20, 5), (27, -2), (27, 5), (24, 1)] {
            let tiled = plan.pixel_with_blur(x, y, read, Some((rect, &samples)));
            let reference = plan.pixel(x, y, read);
            // 遠い周期から読み込む参照と、元の周期で補間する中間面では丸めが異なる。
            for (actual, expected) in tiled.into_iter().zip(reference) {
                assert!(
                    (actual - expected).abs() < 0.0001,
                    "{edge:?} at ({x}, {y}): {actual} != {expected}"
                );
            }
        }
    }
}

fn blur_intermediate(
    plan: FramePlan,
    roi: Rect,
    read: &impl Fn(i32, i32) -> Pixel,
) -> Option<(Rect, Vec<Pixel>)> {
    let rect = plan.blur_intermediate_bounds(roi)?;
    let samples = (rect.top..rect.bottom)
        .flat_map(|y| {
            (rect.left..rect.right).map(move |x| plan.blur_intermediate_pixel(x, y, read))
        })
        .collect();
    Some((rect, samples))
}

#[test]
fn exposure_direction_constrains_gain() {
    let mut settings = still();
    settings.exposure.value.ev = -1.0;
    let read = |_, _| [0.5, 1.0, -0.5, 1.0];
    for (direction, expected) in [
        (ExposureDirection::Both, [0.25, 0.5, -0.25, 1.0]),
        (ExposureDirection::Brighten, [1.0, 2.0, -1.0, 1.0]),
        (ExposureDirection::Darken, [0.25, 0.5, -0.25, 1.0]),
    ] {
        settings.exposure.value.direction = direction;
        close(
            settings.prepare(0.0, BOUNDS, FULL).pixel(3, 3, read),
            expected,
        );
    }
}

#[test]
fn rgb_scaling_and_shift_compose_with_an_independent_center() {
    let mut settings = still();
    settings.rgb.value = SpatialRgb {
        scale: [2.0, 1.0, 1.0],
        center: [0.0, 0.5],
        shift: [1.0, 0.0, -1.0],
        direction: 0.0,
        follow: 1.0,
    };
    let plan = settings.prepare(0.0, BOUNDS, FULL);
    // 出力 x=3 の中心は 3.5。赤は (3.5-1)/2=1.25、青は 4.5 を読む。
    let sample = |x, _| [x as f32, x as f32, x as f32, (x + 1) as f32 / 8.0];
    close(plan.pixel(3, 3, sample), [0.75, 3.0, 4.0, 0.625]);
}

#[test]
fn follow_slide_contributes_only_when_slide_moves() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([36.0, 22.0]);
    settings.rgb.value.follow = 1.0;
    assert_eq!(settings.prepare(0.0, BOUNDS, FULL).rgb_offset_x, [0.0; 3]);
    settings.motion.mode = Mode::Wiggle;
    assert!((1..20).any(|frame| {
        let plan = settings.prepare(f64::from(frame) / 30.0, BOUNDS, FULL);
        plan.rgb_offset_x[0] != 0.0
            && plan.rgb_offset_x[1] == 0.0
            && plan.rgb_offset_x[0] == -plan.rgb_offset_x[2]
    }));
    settings.slide.value.distance = SlideDistance::Pixels([0.0; 2]);
    assert_eq!(settings.prepare(0.1, BOUNDS, FULL).rgb_offset_x, [0.0; 3]);
}

#[test]
fn follow_slide_sees_keyframes_in_static_mode() {
    let mut settings = still();
    settings.motion.amount = 0.5;
    settings.slide.value.distance = SlideDistance::Pixels([60.0, 0.0]);
    settings.rgb.value.follow = 1.0;
    let times = [0.5 - FOLLOW_SAMPLE_SECONDS, 0.5 + FOLLOW_SAMPLE_SECONDS];
    // 1 秒に 60 px 移動すると、30 fps 相当で 2 px。共通の強さ 50% で色は 1 px ずれる。
    let moving = times.map(|time| {
        let mut sample = settings.slide_sample(time);
        sample.motion.amount = time as f32;
        sample
    });
    let plan =
        settings.prepare_sampled(0.5, BOUNDS, BOUNDS.unscaled_size(FULL), FULL, Some(moving));
    assert!((plan.rgb_offset_x[0] + 1.0).abs() < 1.0e-5);
    assert_eq!(plan.rgb_offset_x[1], 0.0);
    assert!((plan.rgb_offset_x[2] - 1.0).abs() < 1.0e-5);
    let stopped = times.map(|time| settings.slide_sample(time));
    assert_eq!(
        settings
            .prepare_sampled(0.5, BOUNDS, BOUNDS.unscaled_size(FULL), FULL, Some(stopped))
            .rgb_offset_x,
        [0.0; 3],
    );

    settings.motion.amount = 1.0;
    settings.slide.value.distance = SlideDistance::Fraction([0.0; 2]);
    assert!(settings.follows_slide());
    let crossing = times.map(|time| {
        let mut sample = settings.slide_sample(time);
        sample.slide.value.distance = SlideDistance::Fraction([(time - 0.5) as f32, 0.0]);
        sample.slide.value.direction = 90.0;
        sample
    });
    // 毎秒 100% の水平移動。120 px 幅で 90 度回し、垂直 1/2 プレビューでは 30 fps 換算で 2 px。
    let plan = settings.prepare_sampled(0.5, BOUNDS, [120.0, 60.0], [0.25, 0.5], Some(crossing));
    assert_eq!(plan.slide, [0.0; 2]);
    assert!(plan.rgb_offset_x.iter().all(|value| value.abs() < 1.0e-5));
    assert_eq!(plan.rgb_offset_y, [-2.0, 0.0, 2.0]);
}

#[test]
fn follow_slide_moves_rgb_even_when_the_rgb_event_is_idle() {
    let mut settings = still();
    settings.motion.mode = Mode::Burst;
    settings.motion.duration = 0.2;
    settings.motion.sync = 0.0;
    settings.slide.value.distance = SlideDistance::Pixels([36.0, 22.0]);
    settings.rgb.value.shift = [4.0, 0.0, -4.0];
    let time = (0..1200)
        .map(|frame| f64::from(frame) / 120.0)
        .find(|&time| {
            let a = settings.prepare(time - FOLLOW_SAMPLE_SECONDS, BOUNDS, FULL);
            let b = settings.prepare(time + FOLLOW_SAMPLE_SECONDS, BOUNDS, FULL);
            settings.prepare(time, BOUNDS, FULL).rgb_offset_x == [0.0; 3]
                && (b.slide[0] - a.slide[0]).abs() > 0.1
        })
        .expect("スライドだけが移動する時刻");
    settings.rgb.value.follow = 1.0;
    let offset = settings.prepare(time, BOUNDS, FULL).rgb_offset_x;
    assert!(offset[0].abs() > 0.1);
    assert_eq!(offset[1], 0.0);
    assert_eq!(offset[0], -offset[2]);
    settings.slide.value.distance = SlideDistance::Pixels([0.0; 2]);
    assert_eq!(settings.prepare(time, BOUNDS, FULL).rgb_offset_x, [0.0; 3]);
}

#[test]
fn event_sync_controls_timing_without_sharing_operator_amplitudes() {
    let mut settings = Settings::default();
    settings.motion.mode = Mode::Hold;
    settings.motion.duration = 0.3;
    settings.motion.probability = 0.6;
    settings.motion.sync = 1.0;
    settings.slide.value.distance = SlideDistance::Pixels([36.0, 22.0]);
    settings.exposure.value.ev = 0.5;
    settings.exposure.rate = 1.7;
    settings.exposure.seed_offset = 7;
    let state = |settings: Settings, frame| {
        let plan = settings.prepare(f64::from(frame) / 60.0, BOUNDS, FULL);
        (plan.slide[0] != 0.0, plan.exposure != 1.0)
    };
    assert!((0..180).any(|frame| state(settings, frame).0));
    assert!((0..180).any(|frame| !state(settings, frame).0));
    assert!((0..180).all(|frame| {
        let (slide, exposure) = state(settings, frame);
        slide == exposure
    }));
    settings.motion.sync = 0.0;
    assert!((0..180).any(|frame| {
        let (slide, exposure) = state(settings, frame);
        slide != exposure
    }));
}

#[test]
fn same_time_and_seed_are_independent_of_evaluation_order() {
    let mut settings = Settings::default();
    settings.slide.value.distance = SlideDistance::Pixels([36.0, 22.0]);
    let time = 0.375;
    for mode in [
        Mode::Wiggle,
        Mode::Burst,
        Mode::Hold,
        Mode::Spike,
        Mode::Static,
    ] {
        settings.motion.mode = mode;
        let before = settings.prepare(time, BOUNDS, FULL).slide;
        for other in [-5.0, 8.0, 0.0, 0.5] {
            let _ = settings.prepare(other, BOUNDS, FULL);
        }
        assert_eq!(settings.prepare(time, BOUNDS, FULL).slide, before);
    }
}

#[test]
fn rounding_at_neutral_values_preserves_the_pixel_and_skips_the_blur_pass() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([f32::EPSILON; 2]);
    settings.rotation.value.degrees = -f32::EPSILON;
    settings.scale.value.grow = f32::EPSILON;
    settings.rgb.value.scale = [1.0 + f32::EPSILON, 1.0, 1.0 - f32::EPSILON];
    settings.rgb.value.shift = [f32::EPSILON, 0.0, -f32::EPSILON];
    settings.rgb.value.follow = f32::EPSILON;
    settings.blur.value.radius = f32::EPSILON;
    settings.seam_blur = f32::EPSILON;
    settings.exposure.value.ev = f32::EPSILON;
    let plan = settings.prepare(0.0, BOUNDS, FULL);
    assert!(!settings.follows_slide());
    assert!(plan.blur_intermediate_bounds(BOUNDS).is_none());
    let original = [1.25, -0.25, 0.1, 0.5];
    assert_eq!(
        plan.pixel(3, 2, |x, y| {
            assert_eq!((x, y), (3, 2));
            original
        }),
        original
    );

    settings.slide.value.distance = SlideDistance::Pixels([0.01, 0.0]);
    let plan = settings.prepare(0.0, BOUNDS, FULL);
    let sample = plan.pixel(3, 2, |x, _| [x as f32, 0.0, 0.0, 1.0]);
    assert!((sample[0] - 2.99).abs() < 1.0e-5);
}

#[test]
fn expanded_blur_reaches_each_pixel_across_a_large_radius() {
    let mut settings = still();
    settings.blur.value.radius = 256.0;
    settings.blur.value.aspect = 0.0;
    settings.edge = Edge::Clamp;
    let wide = Rect {
        right: 1537,
        bottom: 1,
        ..BOUNDS
    };
    let plan = settings.prepare(0.0, wide, FULL);
    // 半径が256 pxなので、中心から左右とも256画素に細線の光が届く。
    let read = |x, _| [f32::from(u8::from(x == 768)), 0.0, 0.0, 1.0];
    for x in 512..=1024 {
        let sample = plan.pixel(x, 0, read);
        assert!(sample[0] > 0.0, "細線が画素 {x} に届かない");
    }
    for x in [511, 1025] {
        assert_eq!(plan.pixel(x, 0, read)[0], 0.0);
    }
}

#[test]
fn compounded_transforms_preserve_edge_sampling_beyond_i32() {
    let mut settings = still();
    settings.rotation.value.degrees = 180.0;
    settings.rotation.value.center[0] = 3.0;
    settings.scale.value.shrink = 0.99;
    settings.scale.value.center[0] = -2.0;
    settings.rgb.value.scale[0] = 0.01;
    let source = Rect {
        right: 30_000,
        bottom: 1080,
        ..BOUNDS
    };
    let read = |x, _| [x as f32, 0.0, 0.0, 1.0];
    // 赤の参照列 2,392,510,208 を 60,000 px の鏡面周期に戻す。
    let folded = settings.prepare(0.0, source, FULL);
    assert_eq!(folded.pixel(0, 540, read)[0], 10_208.0);
    assert_ne!(
        folded.pixel(128, 540, read)[0],
        folded.pixel(0, 540, read)[0]
    );

    settings.edge = Edge::Repeat;
    assert_eq!(
        settings.prepare(0.0, source, FULL).pixel(0, 540, read)[0],
        10_208.0
    );
    settings.edge = Edge::Clamp;
    assert_eq!(
        settings.prepare(0.0, source, FULL).pixel(0, 540, read)[0],
        29_999.0
    );
    settings.edge = Edge::Transparent;
    assert_eq!(
        settings.prepare(0.0, source, FULL).pixel(0, 540, read)[0],
        0.0
    );
}

#[test]
fn wide_blur_intermediate_keeps_a_far_away_periodic_sample() {
    let mut settings = still();
    settings.rotation.value.degrees = 180.0;
    settings.rotation.value.center[0] = 3.0;
    settings.scale.value.shrink = 0.99;
    settings.scale.value.center[0] = -2.0;
    settings.rgb.value.scale = [0.01; 3];
    settings.blur.value.radius = 8.0;
    let source = Rect {
        right: 30_000,
        bottom: 1080,
        ..BOUNDS
    };
    let output = Rect {
        left: 0,
        top: 540,
        right: 1,
        bottom: 541,
    };
    let solid = [0.5, 1.0, 0.25, 1.0];
    let read = |_, _| solid;
    let plan = settings.prepare(0.0, source, FULL);
    let (rect, pixels) = blur_intermediate(plan, output, &read).expect("ぼかしの中間面");
    assert!(rect.width() > 0 && rect.width() < source.width());
    close(
        plan.pixel_with_blur(0, 540, read, Some((rect, &pixels))),
        solid,
    );
}

#[test]
fn distant_seam_blur_preserves_the_pixel_distance_to_the_boundary() {
    let source = Rect {
        right: 30_000,
        bottom: 1,
        ..BOUNDS
    };
    let mut settings = still();
    settings.edge = Edge::Repeat;
    settings.seam_blur = 512.0;
    settings.seam_width = 416.0;
    let mut plan = settings.prepare(0.0, source, FULL);
    plan.slide[0] = -2_400_030_208.0;
    plan.seam_blur[1] = 0.0;
    // 周期で戻すと x=208。継ぎ目から幅の半分にあるため、左右512 pxの平均が25%混ざる。
    let read = |x, _| [x as f32, 0.0, 0.0, 1.0];
    assert_eq!(plan.pixel(0, 0, read)[0], 3_958.0);
}

#[test]
fn on_beat_keeps_random_amplitudes_and_only_aligns_shared_events() {
    use kinejolt_core::{BeatTiming, Mode, Settings};
    let mut settings = Settings::default();
    settings.motion.mode = Mode::Hold;
    settings.motion.frequency = 4.0;
    settings.motion.duration = 0.2;
    settings.motion.randomness = 1.0;
    settings.motion.sync = 1.0;
    settings.motion.beat = Some(BeatTiming {
        origin_seconds: 0.125,
        on_beat: true,
    });

    let first = settings.time_signals(0.125);
    let second = settings.time_signals(0.375);
    assert!(first.iter().all(|value| *value != 0.0));
    assert!(second.iter().all(|value| *value != 0.0));
    assert_ne!(first.map(f32::abs), second.map(f32::abs));
    assert_eq!(settings.time_signals(0.20), [0.0; 2]);

    let mut shifted = settings;
    shifted.motion.beat.as_mut().unwrap().origin_seconds = -0.125;
    assert_eq!(shifted.time_signals(-0.125), first);
    assert_eq!(shifted.time_signals(0.125), second);

    let mut decimal_origin = settings;
    decimal_origin.motion.frequency = 8.0;
    decimal_origin.motion.beat.as_mut().unwrap().origin_seconds = 0.1;
    // 120 BPM の 1/4 拍を、0.1 秒を基準に 2 周期進めた位置。
    assert_eq!(decimal_origin.time_signals(0.349_999), [0.0; 2]);
    assert_ne!(decimal_origin.time_signals(0.35), [0.0; 2]);

    let mut delayed = settings;
    delayed.motion.beat.as_mut().unwrap().on_beat = false;
    assert_eq!(delayed.time_signals(0.125), [0.0; 2]);
    delayed.motion.sync = 0.0;
    settings.motion.sync = 0.0;
    for seconds in [-0.375, 0.125, 0.135, 0.375, 0.45, 10.3125] {
        assert_eq!(
            settings.time_signals(seconds),
            delayed.time_signals(seconds)
        );
    }
}

#[test]
fn tempo_and_beat_interval_define_the_cycle_frequency() {
    use kinejolt_core::frequency_from_bpm;

    assert_eq!(frequency_from_bpm(120.0, 1, 1), 2.0);
    assert_eq!(frequency_from_bpm(120.0, 2, 1), 1.0);
    assert_eq!(frequency_from_bpm(120.0, 1, 4), 8.0);
    assert_eq!(frequency_from_bpm(127.5, 1, 3), 6.375);
    assert_eq!(frequency_from_bpm(120.0, 2, 3), 3.0);
}
