use kinejolt_core::{
    Rect, Settings,
    cpu::{Format, Layout, RenderError, render},
};

#[test]
fn identity_copies_a_partial_rect_and_preserves_row_padding() {
    let bounds = Rect {
        left: 2,
        top: 3,
        right: 4,
        bottom: 5,
    };
    let source = Layout {
        rect: bounds,
        stride: 12,
        upside_down: true,
        format: Format::Bgra8,
    };
    let destination = Layout {
        rect: Rect {
            left: 1,
            top: 3,
            right: 3,
            bottom: 5,
        },
        upside_down: false,
        ..source
    };
    let input = [
        5, 6, 7, 8, 9, 10, 11, 12, 99, 99, 99, 99, 1, 2, 3, 0, 13, 14, 15, 16, 99, 99, 99, 99,
    ];
    let plan = Settings::default().prepare_frame(0.0, bounds, [2.0; 2], [1.0; 2], None, &[]);
    let mut output = [42; 24];

    assert!(matches!(
        render(source, &input, destination, &mut output, &plan, || Err(
            "中断"
        )),
        Err(RenderError::Interrupted("中断"))
    ));
    assert_eq!(output, [42; 24]);
    render(source, &input, destination, &mut output, &plan, || {
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(
        output,
        [
            0, 0, 0, 0, 1, 2, 3, 0, 42, 42, 42, 42, 0, 0, 0, 0, 5, 6, 7, 8, 42, 42, 42, 42
        ]
    );
}

#[test]
fn wide_blur_spreads_an_impulse_across_the_shared_frame_entry() {
    use kinejolt_core::{Edge, Mode};

    let rect = Rect {
        left: 0,
        top: 0,
        right: 21,
        bottom: 21,
    };
    let layout = Layout {
        rect,
        stride: 21 * 16,
        upside_down: false,
        format: Format::Argb32,
    };
    let mut input = vec![0; 21 * 21 * 16];
    let center = 16 * (10 * 21 + 10);
    input[center..center + 16].copy_from_slice(&[1.0_f32; 4].map(f32::to_ne_bytes).concat());
    let mut output = vec![0; input.len()];
    let mut settings = Settings::default();
    settings.motion.mode = Mode::Static;
    settings.blur.value.radius = 8.0;
    settings.edge = Edge::Transparent;
    let plan = settings.prepare_frame(0.0, rect, [21.0; 2], [1.0; 2], None, &[]);
    render(layout, &input, layout, &mut output, &plan, || {
        Ok::<_, ()>(())
    })
    .unwrap();
    for (index, pixel) in output.as_chunks::<16>().0.iter().enumerate() {
        let (x, y) = (index % 21, index / 21);
        let expected = if (2..=18).contains(&x) && (2..=18).contains(&y) {
            1.0 / 289.0
        } else {
            0.0
        };
        for component in pixel.as_chunks::<4>().0 {
            assert!(
                (f32::from_ne_bytes(*component) - expected).abs() < 1e-6,
                "({x}, {y})"
            );
        }
    }
}
