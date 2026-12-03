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
