use std::convert::Infallible;

use kinejolt_core::{
    Edge, Mode, Pixel, Rect, Settings, SlideDistance,
    parameters::{Id, read_transform_sample},
};

const HD: Rect = Rect {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
};

fn still() -> Settings {
    let mut settings = Settings::default();
    settings.motion.mode = Mode::Static;
    settings.edge = Edge::Transparent;
    settings
}

// 赤と緑が元画像での画素中心を示す。補間結果から実際の参照位置を読める。
fn coordinates(x: i32, y: i32) -> Pixel {
    [x as f32 + 0.5, y as f32 + 0.5, 0.0, 1.0]
}

fn corners(rect: Rect) -> [(i32, i32); 4] {
    [
        (rect.left, rect.top),
        (rect.right - 1, rect.top),
        (rect.left, rect.bottom - 1),
        (rect.right - 1, rect.bottom - 1),
    ]
}

#[test]
fn slide_zoom_covers_only_the_missing_area_and_keeps_travel() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([192.0, 0.0]);
    let unchanged = settings.prepare(0.0, HD, [1.0; 2]);
    assert_eq!(unchanged.pixel(0, 540, coordinates)[3], 0.0);
    assert_eq!(unchanged.pixel(192, 540, coordinates)[3], 1.0);

    settings.auto_zoom = 0.5;
    let halfway = settings.prepare(0.0, HD, [1.0; 2]);
    assert_eq!(halfway.pixel(94, 540, coordinates)[3], 0.0);
    assert_eq!(halfway.pixel(96, 540, coordinates)[3], 1.0);

    settings.auto_zoom = 1.0;
    let covered = settings.prepare(0.0, HD, [1.0; 2]);
    for (x, y) in corners(HD) {
        assert_eq!(covered.pixel(x, y, coordinates)[3], 1.0);
    }
    assert!((covered.pixel(1152, 540, coordinates)[0] - 960.0).abs() <= 0.5);
    let source_span =
        covered.pixel(1452, 540, coordinates)[0] - covered.pixel(852, 540, coordinates)[0];
    assert!((source_span - 500.0).abs() < 0.1);

    settings.scale.value.grow = 0.3;
    let already_covered = settings.prepare(0.0, HD, [1.0; 2]);
    settings.auto_zoom = 0.0;
    let manual = settings.prepare(0.0, HD, [1.0; 2]);
    for (x, y) in corners(HD) {
        assert_eq!(
            already_covered.pixel(x, y, coordinates),
            manual.pixel(x, y, coordinates)
        );
    }
}

#[test]
fn full_zoom_covers_an_edge_rounded_out_of_bounds() {
    let bounds = Rect { right: 2048, ..HD };
    let mut settings = still();
    settings.auto_zoom = 1.0;
    assert!(settings.prepare(0.0, bounds, [1.0; 2]).identity());

    settings.slide.value.distance = SlideDistance::Pixels([-307.1, 0.0]);
    settings.scale.value.grow = 0.2;
    settings.scale.value.center = [0.25, 0.5];
    let plan = settings.prepare(0.0, bounds, [1.0; 2]);
    for (x, y) in corners(bounds) {
        assert_eq!(plan.pixel(x, y, coordinates)[3], 1.0, "({x}, {y})");
    }
}

#[test]
fn full_zoom_covers_an_edge_with_fused_multiply_add() {
    let bounds = Rect {
        right: 1280,
        bottom: 720,
        ..HD
    };
    let mut settings = still();
    settings.auto_zoom = 1.0;
    settings.slide.value.distance = SlideDistance::Pixels([-875.14, 0.0]);
    settings.scale.value.grow = 0.76;
    settings.scale.value.center = [0.1, 0.5];
    let plan = settings.prepare(0.0, bounds, [1.0; 2]);
    let rightmost_center = 1279.5;
    // 回転のない右端で GPU が積和を融合する場合の参照先。
    let sample_x = plan.inverse_rotation[0]
        .mul_add(rightmost_center - plan.slide[0], plan.transform_offset[0]);
    assert!(sample_x <= rightmost_center, "{sample_x}");
}

#[test]
fn zero_slide_still_covers_rotation_and_shrink_with_offset_centers() {
    let mut settings = still();
    settings.rotation.value.degrees = 27.0;
    settings.rotation.value.center = [0.2, 0.3];
    settings.scale.value.shrink = 0.12;
    settings.scale.value.center = [0.7, 0.6];
    let bounds = Rect {
        left: -93,
        top: 12,
        right: 867,
        bottom: 282,
    };
    let preview = [0.5, 0.25];
    let before = settings.prepare(0.0, bounds, preview);
    assert!(
        corners(bounds)
            .into_iter()
            .any(|(x, y)| before.pixel(x, y, coordinates)[3] == 0.0)
    );
    settings.auto_zoom = 1.0;
    let after = settings.prepare(0.0, bounds, preview);
    for (x, y) in corners(bounds).into_iter().rev() {
        assert_eq!(after.pixel(x, y, coordinates)[3], 1.0, "({x}, {y})");
    }
    // 画面を覆うのに必要な分に近ければ、少なくとも一つの角が入力の外周近くを参照する。
    assert!(corners(bounds).into_iter().any(|(x, y)| {
        let [x, y, ..] = after.pixel(x, y, coordinates);
        x - (bounds.left as f32) < 0.51
            || bounds.right as f32 - x < 0.51
            || y - (bounds.top as f32) < 0.51
            || bounds.bottom as f32 - y < 0.51
    }));
}

#[test]
fn thin_frame_with_a_shifted_origin_keeps_opaque_edges() {
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([-1.880_811_1, -84.408_61]);
    settings.rotation.value.degrees = 1.927_903_5;
    settings.scale.value.shrink = 0.88;
    settings.auto_zoom = 1.0;
    let bounds = Rect {
        left: 456,
        top: -2740,
        right: 458,
        bottom: -2590,
    };
    let plan = settings.prepare(0.0, bounds, [1.0; 2]);
    for (x, y) in corners(bounds) {
        assert_eq!(plan.pixel(x, y, coordinates)[3], 1.0);
    }
}

#[test]
fn animated_pixel_and_percent_slide_have_equal_coverage_and_follow() {
    let mut settings = still();
    settings.motion.mode = Mode::Wiggle;
    settings.motion.amount = 0.65;
    settings.slide.amount = 0.75;
    settings.slide.value.direction = 18.0;
    settings.slide.value.spread = 64.0;
    settings.rgb.value.follow = 0.8;

    let mut first_sample = None;
    for seconds in [0.0, 0.17, 0.32, 0.8] {
        settings.slide.value.distance = SlideDistance::Pixels([240.0, 135.0]);
        settings.auto_zoom = 0.0;
        let before = settings.prepare(seconds, HD, [1.0; 2]);
        settings.auto_zoom = 1.0;
        let pixels = settings.prepare(seconds, HD, [1.0; 2]);
        settings.slide.value.distance = SlideDistance::Fraction([0.125; 2]);
        let percent = settings.prepare(seconds, HD, [1.0; 2]);
        // 比較するのは色収差を適用する直前に加える速度由来のずれ。
        assert_eq!(pixels.rgb_offset_x, before.rgb_offset_x);
        assert_eq!(pixels.rgb_offset_y, before.rgb_offset_y);
        for (x, y) in corners(HD) {
            assert_eq!(
                pixels.pixel(x, y, coordinates),
                percent.pixel(x, y, coordinates)
            );
        }
        let middle = percent.pixel(960, 540, coordinates);
        if let Some(previous) = first_sample.replace(middle) {
            assert_ne!(middle, previous);
        }
        let mut geometry_only = settings;
        geometry_only.rgb.value.follow = 0.0;
        let plan = geometry_only.prepare(seconds, HD, [1.0; 2]);
        for (x, y) in corners(HD) {
            assert_eq!(plan.pixel(x, y, coordinates)[3], 1.0);
        }
    }
}

#[test]
fn shutter_applies_the_auto_zoom_value_at_each_sample_time() {
    let mut settings = still();
    settings.auto_zoom = 1.0;
    let sample = |seconds, x, auto_zoom| {
        read_transform_sample(seconds, |id| {
            Ok::<_, Infallible>(match id {
                Id::Mode => 5.0,
                Id::SlideX => x,
                Id::AutoZoom => auto_zoom,
                _ => id.spec().initial_value(),
            })
        })
        .unwrap()
    };
    let samples = [sample(-0.01, 192.0, 100.0), sample(0.01, 380.0, 0.0)];
    let plan = settings.prepare_frame(0.0, HD, [1920.0, 1080.0], [1.0; 2], None, &samples);
    assert_eq!(plan.pixel_with_blur(0, 540, coordinates, None)[3], 0.5);
    assert_eq!(plan.pixel_with_blur(600, 540, coordinates, None)[3], 1.0);
}

#[test]
fn a_unit_linear_transform_still_samples_its_offset() {
    let mut frame = still().prepare(0.0, HD, [1.0; 2]);
    frame.transform_offset = [3.0, 0.0];
    assert_eq!(frame.pixel(10, 20, coordinates), [13.5, 20.5, 0.0, 1.0]);
}

#[test]
fn partial_output_has_the_same_framing_as_full_output() {
    use kinejolt_core::cpu::{Format, Layout, render};

    let bounds = Rect {
        left: -7,
        top: 3,
        right: 13,
        bottom: 15,
    };
    let source = Layout {
        rect: bounds,
        stride: 20 * 4,
        upside_down: false,
        format: Format::Bgra8,
    };
    let input: Vec<u8> = (0..240).flat_map(|value| [value, 0, 0, 255]).collect();
    let mut settings = still();
    settings.slide.value.distance = SlideDistance::Pixels([-4.0, 3.0]);
    settings.rotation.value.degrees = 17.0;
    settings.auto_zoom = 1.0;
    let plan = settings.prepare_frame(0.0, bounds, [20.0, 12.0], [1.0; 2], None, &[]);

    let draw = |target: Layout| {
        let mut output = vec![0; target.buffer_len().unwrap()];
        render(source, &input, target, &mut output, &plan, || {
            Ok::<_, ()>(())
        })
        .unwrap();
        output
    };
    let full = draw(source);
    let partial = draw(Layout {
        rect: Rect { right: 1, ..bounds },
        stride: 8 * 4,
        ..source
    });
    let (full_rows, _) = full.as_chunks::<{ 20 * 4 }>();
    let (partial_rows, _) = partial.as_chunks::<{ 8 * 4 }>();
    for (full_row, partial_row) in full_rows.iter().zip(partial_rows) {
        assert_eq!(&full_row[..8 * 4], partial_row);
        assert!(
            full_row
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
    }
}
