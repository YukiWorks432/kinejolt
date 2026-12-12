#![cfg(any(windows, target_os = "macos"))]

use kinejolt_core::{
    Edge, Mode, Rect, Settings, Shutter, TransformSample,
    cpu::{self, Format, Layout},
};
use kinejolt_wgpu::Renderer;

#[test]
#[ignore = "対応する Vulkan または Metal の実機が必要"]
fn all_formats_match_cpu_with_partial_padded_frames() {
    let renderer = Renderer::default();
    let source = Rect {
        left: 2,
        top: -1,
        right: 33,
        bottom: 20,
    };
    let destination = Rect {
        left: -2,
        top: 0,
        right: 24,
        bottom: 12,
    };
    let mut settings = Settings::default();
    settings.motion.mode = Mode::Static;
    settings.motion.amount = 1.0;
    settings.rotation.value.degrees = 17.0;
    settings.auto_zoom = 1.0;
    settings.scale.value.grow = 0.2;
    settings.rgb.value.shift = [-2.0, 0.0, 1.5];
    settings.exposure.value.ev = 0.5;
    settings.blur.value.direction = 27.0;
    settings.blur.value.aspect = 0.8;
    settings.seam_blur = 3.0;
    settings.seam_width = 4.0;
    let samples = Shutter {
        angle: 180.0,
        phase: -90.0,
        samples: 4,
    }
    .offsets(1.0 / 24.0)
    .enumerate()
    .map(|(index, time)| {
        let mut rotation = settings.rotation;
        rotation.value.degrees -= index as f32;
        TransformSample {
            seconds: time,
            motion: settings.motion,
            slide: settings.slide,
            auto_zoom: settings.auto_zoom,
            rotation,
            scale: settings.scale,
        }
    })
    .collect::<Vec<_>>();
    for format in [
        Format::Argb8,
        Format::Argb16,
        Format::Argb32,
        Format::Bgra8,
        Format::Bgra32,
    ] {
        let pixel = format.bytes_per_pixel();
        let source = Layout {
            rect: source,
            stride: source.width() as usize * pixel + 12,
            upside_down: true,
            format,
        };
        let target = Layout {
            rect: destination,
            stride: destination.width() as usize * pixel + 12,
            upside_down: false,
            format,
        };
        let mut input = vec![0xcc; source.buffer_len().unwrap()];
        for y in source.rect.top..source.rect.bottom {
            for x in source.rect.left..source.rect.right {
                let a = [0.0, 0.25, 0.75, 1.0][(x + y).rem_euclid(4) as usize];
                let b = (x - source.rect.left) as f32 / 30.0;
                let c = (y - source.rect.top) as f32 / 20.0;
                let value = match format {
                    Format::Argb8 => [a, b * a, c * a, 0.25 * a]
                        .map(|i| (i * 255.0).round() as u8)
                        .to_vec(),
                    Format::Argb16 => [a, b * a, c * a, 0.25 * a]
                        .map(|i| ((i * 32768.0).round() as u16).to_ne_bytes())
                        .concat(),
                    Format::Argb32 => [a, -b * a, 2.0 * c * a, 0.25 * a]
                        .map(f32::to_ne_bytes)
                        .concat(),
                    Format::Bgra8 => [0.25, c, b, a].map(|i| (i * 255.0).round() as u8).to_vec(),
                    Format::Bgra32 => [-0.25, 2.0 * c, b, a].map(f32::to_ne_bytes).concat(),
                };
                let offset = source.row(y) + (x - source.rect.left) as usize * pixel;
                input[offset..offset + pixel].copy_from_slice(&value);
            }
        }
        for (edge, blur) in [
            (Edge::Unfold, 0.0),
            (Edge::Repeat, 3.0),
            (Edge::Clamp, 7.0),
            (Edge::Transparent, 11.0),
        ] {
            settings.edge = edge;
            settings.blur.value.radius = blur;
            let plan =
                settings.prepare_frame(0.0, source.rect, [31.0, 21.0], [1.0; 2], None, &samples);
            let mut expected = vec![0xa5; target.buffer_len().unwrap()];
            let mut actual = vec![0xa5; expected.len()];
            cpu::render(source, &input, target, &mut expected, &plan, || {
                Ok::<_, ()>(())
            })
            .unwrap();
            renderer
                .render(source, &input, target, &mut actual, &plan)
                .unwrap();
            let component = pixel / 4;
            let mut max = 0.0f32;
            for y in target.rect.top..target.rect.bottom {
                let start = target.row(y);
                let end = start + target.rect.width() as usize * pixel;
                for (a, b) in expected[start..end]
                    .chunks_exact(component)
                    .zip(actual[start..end].chunks_exact(component))
                {
                    let read = |v: &[u8]| match component {
                        1 => f32::from(v[0]),
                        2 => f32::from(u16::from_ne_bytes(v.try_into().unwrap())),
                        _ => f32::from_ne_bytes(v.try_into().unwrap()),
                    };
                    let difference = (read(a) - read(b)).abs();
                    assert!(difference.is_finite());
                    max = max.max(difference);
                }
                assert_eq!(&actual[end..start + target.stride], &[0xa5; 12]);
            }
            let tolerance = if component == 4 { 0.0002 } else { 1.0 };
            println!("{format:?} {edge:?} radius={blur} max_diff={max}");
            assert!(
                max <= tolerance,
                "{format:?}, {edge:?}, radius={blur}: {max} > {tolerance}"
            );
        }
    }
}

#[test]
#[ignore = "対応する Vulkan または Metal の実機が必要"]
fn invalid_input_leaves_destination_untouched() {
    let source = Layout {
        rect: Rect {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        },
        stride: 4,
        upside_down: false,
        format: Format::Bgra8,
    };
    let settings = Settings::default();
    let plan = settings.prepare_frame(0.0, source.rect, [1.0; 2], [1.0; 2], None, &[]);
    let mut output = [0x5a; 4];
    assert!(
        Renderer::default()
            .render(source, &[0; 3], source, &mut output, &plan)
            .is_err()
    );
    assert_eq!(output, [0x5a; 4]);
}
