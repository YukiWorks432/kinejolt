use kinejolt_core::{
    Edge, Mode, Pixel, Rect, RenderPlan, Settings, Shutter, SlideDistance, TransformSample,
};

const BOUNDS: Rect = Rect {
    left: 0,
    top: 0,
    right: 8,
    bottom: 8,
};

fn still() -> Settings {
    let mut settings = Settings::default();
    settings.motion.mode = Mode::Static;
    settings.edge = Edge::Transparent;
    settings
}

fn plan(current: &Settings, samples: &[Settings]) -> RenderPlan {
    let samples: Vec<_> = samples
        .iter()
        .map(|settings| TransformSample {
            seconds: 0.0,
            motion: settings.motion,
            slide: settings.slide,
            auto_zoom: settings.auto_zoom,
            rotation: settings.rotation,
            scale: settings.scale,
        })
        .collect();
    current.prepare_frame(0.0, BOUNDS, [8.0; 2], [1.0; 2], None, &samples)
}

fn marker(x: i32, y: i32) -> impl Fn(i32, i32) -> Pixel {
    move |px, py| {
        if (px, py) == (x, y) {
            // 乗算済みの半透明色。HDR の負値と 1 を超える成分を含む。
            [2.0, -0.5, 0.0, 0.5]
        } else {
            [0.0; 4]
        }
    }
}

#[test]
fn shutter_uses_render_frame_duration_and_sample_midpoints() {
    let mut shutter = Shutter {
        angle: 180.0,
        phase: -90.0,
        samples: 4,
    };
    // 1フレーム8 ticks の場合、露光は -2〜+2 ticks。
    assert_eq!(
        shutter.offsets(8.0).collect::<Vec<_>>(),
        [-1.5, -0.5, 0.5, 1.5]
    );
    shutter.phase = 0.0;
    assert_eq!(
        shutter.offsets(-8.0).collect::<Vec<_>>(),
        [-0.5, -1.5, -2.5, -3.5]
    );
    shutter.angle = 0.0;
    assert_eq!(shutter.offsets(8.0).count(), 0);
}

#[test]
fn horizontal_and_diagonal_taps_share_the_input_and_average_premultiplied_hdr() {
    let current = still();
    for [x, y] in [[2, 0], [2, 2]] {
        let mut early = current;
        early.slide.value.distance = SlideDistance::Pixels([x as f32, y as f32]);
        let mut late = current;
        late.slide.value.distance = SlideDistance::Pixels([-x as f32, -y as f32]);
        let blur = plan(&current, &[early, late]);
        let read = marker(3, 3);
        for (px, py) in [(3 - x, 3 - y), (3 + x, 3 + y)] {
            assert_eq!(
                blur.pixel_with_blur(px, py, &read, None),
                [1.0, -0.25, 0.0, 0.25]
            );
        }
        assert_eq!(blur.pixel_with_blur(3, 3, &read, None), [0.0; 4]);
    }
}

#[test]
fn rotation_and_zoom_take_distinct_trajectories() {
    let current = still();
    let mut rotated = current;
    rotated.rotation.value.degrees = 90.0;
    let rotation = plan(&current, &[current, rotated]);
    let read = marker(5, 4);
    // (5.5, 4.5) を (4, 4) の周りに90度回転すると (3.5, 5.5)。
    let pixel = rotation.pixel_with_blur(3, 5, &read, None);
    assert!((pixel[0] - 1.0).abs() < 1.0e-6);
    assert!((pixel[3] - 0.25).abs() < 1.0e-6);

    let mut zoomed = current;
    zoomed.scale.value.center = [0.0625; 2];
    zoomed.scale.value.grow = 1.0;
    let scale = plan(&current, &[current, zoomed]);
    // (0.5, 0.5) を中心に2倍にすると (2.5, 1.5) は (4.5, 2.5) に移る。
    assert_eq!(
        scale.pixel_with_blur(4, 2, marker(2, 1), None),
        [1.0, -0.25, 0.0, 0.25]
    );
}

#[test]
fn a_stationary_shutter_keeps_its_pose_even_if_the_render_time_is_outside_it() {
    let current = still();
    let mut pose = current;
    pose.slide.value.distance = SlideDistance::Pixels([2.0, 0.0]);
    let blur = plan(&current, &[pose; 8]);
    assert_eq!(
        blur.pixel_with_blur(4, 3, marker(2, 3), None),
        [2.0, -0.5, 0.0, 0.5]
    );
    assert_eq!(blur.pixel_with_blur(2, 3, marker(2, 3), None), [0.0; 4]);

    let identity = plan(&current, &[current; 8]);
    assert!(identity.identity());
    assert_eq!(
        identity.pixel_with_blur(2, 3, marker(2, 3), None),
        [2.0, -0.5, 0.0, 0.5]
    );
}
