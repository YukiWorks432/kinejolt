use crate::{MotionContext, ae, controls};
use kinejolt_core::cpu::{self, Format, Layout, RenderError};
use kinejolt_core::{Rect, RenderPlan, Settings, SlideSample};

pub(crate) fn classic(
    input: ae::InData,
    source: &ae::Layer,
    output: &mut ae::Layer,
    motion: MotionContext,
    params: &ae::Parameters<controls::Id>,
    renderer: &kinejolt_wgpu::Renderer,
) -> Result<(), ae::Error> {
    let bounds = rectangle(source)?;
    let preview = preview(input);
    let source_size = if input.is_premiere() || input.width() <= 0 || input.height() <= 0 {
        bounds.unscaled_size(preview)
    } else {
        [input.width() as f32, input.height() as f32]
    };
    let plan = sampled_frame(input, motion, params)?.prepare(bounds, source_size, preview);
    render(input, source, output, &plan, renderer)
}

pub(crate) fn pre_render(
    input: ae::InData,
    extra: &mut ae::PreRenderExtra,
    motion: MotionContext,
    params: &ae::Parameters<controls::Id>,
) -> Result<(), ae::Error> {
    let preview = preview(input);
    let source_size = [input.width() as f32, input.height() as f32];
    let frame = Rect {
        left: 0,
        top: 0,
        right: (source_size[0] * preview[0]).ceil() as i32,
        bottom: (source_size[1] * preview[1]).ceil() as i32,
    };
    let requested = extra.output_request();
    let mut request = requested;
    let sampled = sampled_frame(input, motion, params)?;
    let mut plan = sampled.prepare(frame, source_size, preview);
    if !input.is_premiere() {
        extra
            .callbacks()
            .guid_mix_in_ptr(&motion.cache_key(sampled.settings.motion.seed))?;
    }
    let identity = plan.identity();
    if !identity {
        // 反復や逆変換で、出力の部分矩形から離れた入力画素が必要になる。
        request.rect = sdk_rect(frame).into();
        request.channel_mask = ae::sys::PF_ChannelMask_ARGB as _;
        request.preserve_rgb_of_zero_alpha = 1;
    }
    let layer = extra.callbacks().checkout_layer(
        0,
        0,
        &request,
        input.current_time(),
        input.time_step(),
        input.time_scale(),
    )?;
    if identity {
        // 前段がレイヤーの外へ描画した部分も、素通し時は入力の矩形をそのまま返す。
        extra.set_max_result_rect(ae::Rect::from(layer.max_result_rect));
        extra.set_result_rect(ae::Rect::from(layer.result_rect));
    } else {
        if frame.width() <= 0 || frame.height() <= 0 {
            let sdk_bounds = ae::Rect::from(layer.max_result_rect);
            let bounds = Rect {
                left: sdk_bounds.left,
                top: sdk_bounds.top,
                right: sdk_bounds.right,
                bottom: sdk_bounds.bottom,
            };
            plan = sampled.prepare(bounds, bounds.unscaled_size(preview), preview);
        }
        let bounds = plan.frame().bounds;
        extra.set_max_result_rect(sdk_rect(bounds));
        let requested = ae::Rect::from(requested.rect);
        let left = requested.left.max(bounds.left);
        let top = requested.top.max(bounds.top);
        extra.set_result_rect(ae::Rect {
            left,
            top,
            right: requested.right.min(bounds.right).max(left),
            bottom: requested.bottom.min(bounds.bottom).max(top),
        });
    }
    extra.set_pre_render_data(plan);
    Ok(())
}

pub(crate) fn smart(
    input: ae::InData,
    extra: &ae::SmartRenderExtra,
    renderer: &kinejolt_wgpu::Renderer,
) -> Result<(), ae::Error> {
    smart_worlds(extra, |source, output, plan| {
        render(input, source, output, plan, renderer)
    })
}

pub(crate) fn smart_worlds(
    extra: &ae::SmartRenderExtra,
    run: impl FnOnce(&mut ae::Layer, &mut ae::Layer, &RenderPlan) -> Result<(), ae::Error>,
) -> Result<(), ae::Error> {
    let plan = extra
        .pre_render_data::<RenderPlan>()
        .ok_or(ae::Error::BadCallbackParameter)?;
    let callbacks = extra.callbacks();
    let Some(mut source) = callbacks.checkout_layer_pixels(0)? else {
        return Ok(());
    };
    let result = (|| {
        if let Some(mut output) = callbacks.checkout_output()? {
            run(&mut source, &mut output, plan)?;
        }
        Ok(())
    })();
    result.and(callbacks.checkin_layer_pixels(0))
}

pub(crate) fn rectangle(layer: &ae::Layer) -> Result<Rect, ae::Error> {
    let origin = layer.origin();
    let width = i32::try_from(layer.width()).map_err(|_| ae::Error::BadCallbackParameter)?;
    let height = i32::try_from(layer.height()).map_err(|_| ae::Error::BadCallbackParameter)?;
    Ok(Rect {
        left: origin.h,
        top: origin.v,
        right: origin
            .h
            .checked_add(width)
            .ok_or(ae::Error::BadCallbackParameter)?,
        bottom: origin
            .v
            .checked_add(height)
            .ok_or(ae::Error::BadCallbackParameter)?,
    })
}

fn sdk_rect(rect: Rect) -> ae::Rect {
    ae::Rect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

#[cfg(feature = "benchmark")]
fn seconds(input: ae::InData) -> f64 {
    f64::from(input.current_time()) / f64::from(input.time_scale().max(1))
}

fn sampled_frame(
    input: ae::InData,
    motion: MotionContext,
    params: &ae::Parameters<controls::Id>,
) -> Result<controls::SampledFrame, ae::Error> {
    let seconds = motion.seconds;
    let settings =
        controls::read(|id| controls::ae_value(params, id).map(|value| motion.value(id, value)))?;
    let scale = input.time_scale().max(1);
    let step = input.time_step();
    // 位相の最大 1 フレームと、角度の最大 2 フレームを加えても
    // Adobe に渡す時刻が i32 を超えない範囲で、サブフレームの精度を上げる。
    let extent = (u64::from(input.current_time().unsigned_abs())
        + 3 * u64::from(step.unsigned_abs()))
    .max(1);
    let factor =
        u64::from(96_000_u32.div_ceil(scale)).min((i32::MAX as u64 / extent).max(1)) as u32;
    let scale = scale * factor;
    let center = i64::from(input.current_time()) * i64::from(factor);
    let step = step * factor as i32;
    let shutter = controls::shutter_samples(
        &settings,
        f64::from(step),
        |id| controls::ae_value(params, id),
        |offset| {
            let ticks = i32::try_from(center + offset.round() as i64)
                .map_err(|_| ae::Error::BadCallbackParameter)?;
            controls::read_transform_sample(motion.sample_time(offset / f64::from(scale)), |id| {
                controls::ae_value_at(params, id, ticks, step, scale)
                    .map(|value| motion.value(id, value))
            })
        },
    )?;
    let follow = follow_samples(input, motion, &settings, params);
    Ok(controls::SampledFrame {
        settings,
        seconds,
        follow,
        shutter,
    })
}

fn follow_samples(
    input: ae::InData,
    motion: MotionContext,
    settings: &Settings,
    params: &ae::Parameters<controls::Id>,
) -> Option<[SlideSample; 2]> {
    if !settings.follows_slide() {
        return None;
    }
    let scale = input.time_scale().max(1);
    let largest = input
        .current_time()
        .unsigned_abs()
        .max(input.time_step().unsigned_abs())
        .max(1);
    // 低い time scale のホストでも、フレーム間の小さい時刻を checkout できるようにする。
    let factor = 240_u32
        .div_ceil(scale)
        .min(((i32::MAX as u32 - 1) / largest).max(1));
    let scale = scale * factor;
    let center = i64::from(input.current_time()) * i64::from(factor);
    let step = input.time_step() * factor as i32;
    Some(
        controls::follow_sample_ticks(center, u64::from(scale)).map(|ticks| {
            let time = motion.sample_time((ticks - center) as f64 / f64::from(scale));
            i32::try_from(ticks)
                .ok()
                .and_then(|ticks| {
                    controls::read_slide_sample(time, |id| {
                        controls::ae_value_at(params, id, ticks, step, scale)
                            .map(|value| motion.value(id, value))
                    })
                    .ok()
                })
                .unwrap_or_else(|| settings.slide_sample(time))
        }),
    )
}

fn preview(input: ae::InData) -> [f32; 2] {
    [
        f32::from(input.downsample_x()),
        f32::from(input.downsample_y()),
    ]
    .map(|scale| {
        if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
    })
}

fn layer_format(input: ae::InData, layer: &ae::Layer) -> Result<Format, ae::Error> {
    if input.is_premiere() {
        return match ae::pf::suites::PixelFormat::new()?.pixel_format(layer)? {
            ae::pr::PixelFormat::Bgra4444_8u => Ok(Format::Bgra8),
            ae::pr::PixelFormat::Bgra4444_32f => Ok(Format::Bgra32),
            ae::pr::PixelFormat::Argb4444_8u => Ok(Format::Argb8),
            _ => Err(ae::Error::BadCallbackParameter),
        };
    }
    match layer.bit_depth() {
        8 => Ok(Format::Argb8),
        16 => Ok(Format::Argb16),
        32 => Ok(Format::Argb32),
        _ => Err(ae::Error::BadCallbackParameter),
    }
}

fn layer_layout(input: ae::InData, layer: &ae::Layer) -> Result<Layout, ae::Error> {
    let rect = rectangle(layer)?;
    let format = layer_format(input, layer)?;
    let stride = layer.buffer_stride();
    if stride < layer.width() * format.bytes_per_pixel()
        || stride.checked_mul(layer.height()).is_none()
    {
        return Err(ae::Error::BadCallbackParameter);
    }
    // PF_EffectWorld の行順は画素形式と独立し、rowbytes の符号で決まる。
    Ok(Layout {
        rect,
        stride,
        upside_down: layer.row_bytes() < 0,
        format,
    })
}

fn render(
    input: ae::InData,
    source: &ae::Layer,
    output: &mut ae::Layer,
    plan: &RenderPlan,
    renderer: &kinejolt_wgpu::Renderer,
) -> Result<(), ae::Error> {
    if output.width() == 0 || output.height() == 0 {
        return Ok(());
    }
    let destination = layer_layout(input, output)?;
    let output_bytes = output.buffer_mut();
    if source.width() == 0 || source.height() == 0 {
        output_bytes.fill(0);
        return Ok(());
    }
    let source_layout = layer_layout(input, source)?;
    let source_bytes = source.buffer();
    if !plan.identity() {
        input.interact().abort()?;
        #[cfg(feature = "benchmark")]
        let started = std::time::Instant::now();
        let attempted =
            renderer.render(source_layout, source_bytes, destination, output_bytes, plan);
        input.interact().abort()?;
        #[cfg(feature = "benchmark")]
        crate::benchmark::event(
            "wgpu_render",
            format_args!(
                "host={}\tclip_s={:.6}\twidth={}\theight={}\ttotal_us={}\tresult={attempted:?}",
                if input.is_premiere() {
                    "premiere"
                } else {
                    "after-effects"
                },
                seconds(input),
                destination.rect.width(),
                destination.rect.height(),
                started.elapsed().as_micros(),
            ),
        );
        if attempted.is_ok() {
            return Ok(());
        }
    }
    #[cfg(feature = "benchmark")]
    let started = std::time::Instant::now();
    let result = render_pixels_into(
        input,
        source_layout,
        source_bytes,
        destination,
        output_bytes,
        plan,
    );
    #[cfg(feature = "benchmark")]
    crate::benchmark::event(
        "cpu_render",
        format_args!(
            "host={}\tclip_s={:.6}\twidth={}\theight={}\tpixels_us={}\tresult={result:?}",
            if input.is_premiere() {
                "premiere"
            } else {
                "after-effects"
            },
            seconds(input),
            destination.rect.width(),
            destination.rect.height(),
            started.elapsed().as_micros(),
        ),
    );
    result
}

fn render_pixels_into(
    input: ae::InData,
    source_layout: Layout,
    source_bytes: &[u8],
    destination: Layout,
    output_bytes: &mut [u8],
    plan: &RenderPlan,
) -> Result<(), ae::Error> {
    cpu::render(
        source_layout,
        source_bytes,
        destination,
        output_bytes,
        plan,
        || input.interact().abort(),
    )
    .map_err(|error| match error {
        RenderError::InvalidLayout => ae::Error::BadCallbackParameter,
        RenderError::OutOfMemory => ae::Error::OutOfMemory,
        RenderError::Interrupted(error) => error,
    })
}
