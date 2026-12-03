use crate::{ae, controls};
use kinejolt_core::{Pixel, Rect, RenderPlan, Settings, SlideSample};

pub(crate) fn classic(
    input: ae::InData,
    source: &ae::Layer,
    output: &mut ae::Layer,
    settings: Settings,
    params: &ae::Parameters<controls::Id>,
    #[cfg(all(windows, feature = "cuda"))] renderer: &crate::cuda::software::Renderer,
) -> Result<(), ae::Error> {
    let bounds = rectangle(source)?;
    let preview = preview(input);
    let source_size = if input.is_premiere() || input.width() <= 0 || input.height() <= 0 {
        bounds.unscaled_size(preview)
    } else {
        [input.width() as f32, input.height() as f32]
    };
    let plan = sampled_frame(input, settings, params)?.prepare(bounds, source_size, preview);
    #[cfg(all(windows, feature = "cuda"))]
    if input.is_premiere()
        && !plan.identity()
        && source.width() > 0
        && source.height() > 0
        && output.width() > 0
        && output.height() > 0
        && render_software_cuda(input, source, output, &plan, renderer)?
    {
        return Ok(());
    }
    render(input, source, output, &plan)
}

pub(crate) fn pre_render(
    input: ae::InData,
    extra: &mut ae::PreRenderExtra,
    settings: Settings,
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
    let sampled = sampled_frame(input, settings, params)?;
    let mut plan = sampled.prepare(frame, source_size, preview);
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

pub(crate) fn smart(input: ae::InData, extra: &ae::SmartRenderExtra) -> Result<(), ae::Error> {
    smart_worlds(extra, |source, output, plan| {
        render(input, source, output, plan)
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

pub(crate) fn seconds(input: ae::InData) -> f64 {
    f64::from(input.current_time()) / f64::from(input.time_scale().max(1))
}

fn sampled_frame(
    input: ae::InData,
    settings: Settings,
    params: &ae::Parameters<controls::Id>,
) -> Result<controls::SampledFrame, ae::Error> {
    let seconds = seconds(input);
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
            controls::read_transform_sample(seconds + offset / f64::from(scale), |id| {
                controls::ae_value_at(params, id, ticks, step, scale)
            })
        },
    )?;
    let follow = follow_samples(input, &settings, params);
    Ok(controls::SampledFrame {
        settings,
        seconds,
        follow,
        shutter,
    })
}

fn follow_samples(
    input: ae::InData,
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
            let time = ticks as f64 / f64::from(scale);
            i32::try_from(ticks)
                .ok()
                .and_then(|ticks| {
                    controls::read_slide_sample(time, |id| {
                        controls::ae_value_at(params, id, ticks, step, scale)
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Argb8,
    Argb16,
    Argb32,
    Bgra8,
    Bgra32,
}

impl Format {
    fn for_layer(input: ae::InData, layer: &ae::Layer) -> Result<Self, ae::Error> {
        if input.is_premiere() {
            return match ae::pf::suites::PixelFormat::new()?.pixel_format(layer)? {
                ae::pr::PixelFormat::Bgra4444_8u => Ok(Self::Bgra8),
                ae::pr::PixelFormat::Bgra4444_32f => Ok(Self::Bgra32),
                ae::pr::PixelFormat::Argb4444_8u => Ok(Self::Argb8),
                _ => Err(ae::Error::BadCallbackParameter),
            };
        }
        match layer.bit_depth() {
            8 => Ok(Self::Argb8),
            16 => Ok(Self::Argb16),
            32 => Ok(Self::Argb32),
            _ => Err(ae::Error::BadCallbackParameter),
        }
    }

    fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Argb8 | Self::Bgra8 => 4,
            Self::Argb16 => 8,
            Self::Argb32 | Self::Bgra32 => 16,
        }
    }

    fn indices(self) -> [usize; 4] {
        match self {
            Self::Argb8 | Self::Argb16 | Self::Argb32 => [1, 2, 3, 0],
            Self::Bgra8 | Self::Bgra32 => [2, 1, 0, 3],
        }
    }

    fn straight(self) -> bool {
        matches!(self, Self::Bgra8 | Self::Bgra32)
    }

    fn decode(self, bytes: &[u8]) -> Pixel {
        let mut rgba = self.indices().map(|i| match self {
            Self::Argb8 | Self::Bgra8 => f32::from(bytes[i]) / 255.0,
            Self::Argb16 => {
                f32::from(u16::from_ne_bytes([bytes[i * 2], bytes[i * 2 + 1]])) / 32_768.0
            }
            Self::Argb32 | Self::Bgra32 => {
                f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
            }
        });
        if self.straight() {
            let alpha = rgba[3];
            for channel in &mut rgba[..3] {
                *channel *= alpha;
            }
        }
        rgba
    }

    fn encode(self, mut rgba: Pixel, bytes: &mut [u8]) {
        if self.straight() {
            let alpha = rgba[3];
            for channel in &mut rgba[..3] {
                *channel = if alpha > 0.0 { *channel / alpha } else { 0.0 };
            }
        }
        for (value, i) in rgba.into_iter().zip(self.indices()) {
            match self {
                Self::Argb8 | Self::Bgra8 => {
                    bytes[i] = (value.clamp(0.0, 1.0) * 255.0).round() as u8
                }
                Self::Argb16 => bytes[i * 2..i * 2 + 2].copy_from_slice(
                    &((value.clamp(0.0, 1.0) * 32_768.0).round() as u16).to_ne_bytes(),
                ),
                Self::Argb32 | Self::Bgra32 => {
                    bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_ne_bytes())
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    rect: Rect,
    stride: usize,
    upside_down: bool,
    format: Format,
}

impl Layout {
    fn new(input: ae::InData, layer: &ae::Layer) -> Result<Self, ae::Error> {
        let rect = rectangle(layer)?;
        let format = Format::for_layer(input, layer)?;
        let stride = layer.buffer_stride();
        if stride < layer.width() * format.bytes_per_pixel()
            || stride.checked_mul(layer.height()).is_none()
        {
            return Err(ae::Error::BadCallbackParameter);
        }
        // PF_EffectWorld の行順は画素形式と独立し、rowbytes の符号で決まる。
        Ok(Self {
            rect,
            stride,
            upside_down: layer.row_bytes() < 0,
            format,
        })
    }

    fn row(self, y: i32) -> usize {
        let y = if self.upside_down {
            self.rect.bottom - 1 - y
        } else {
            y - self.rect.top
        };
        y as usize * self.stride
    }

    fn range(self, x: i32, y: i32) -> Option<std::ops::Range<usize>> {
        if !(self.rect.left..self.rect.right).contains(&x)
            || !(self.rect.top..self.rect.bottom).contains(&y)
        {
            return None;
        }
        let size = self.format.bytes_per_pixel();
        let offset = self.row(y) + (x - self.rect.left) as usize * size;
        Some(offset..offset + size)
    }
}

#[cfg(all(windows, feature = "cuda"))]
fn render_software_cuda(
    input: ae::InData,
    source: &ae::Layer,
    output: &mut ae::Layer,
    plan: &RenderPlan,
    renderer: &crate::cuda::software::Renderer,
) -> Result<bool, ae::Error> {
    use crate::cuda::{Format as CudaFormat, software};

    let source_layout = Layout::new(input, source)?;
    let target_layout = Layout::new(input, output)?;
    let layout = |layout: Layout| {
        let format = match layout.format {
            Format::Bgra32 => CudaFormat::PrBgraF32,
            Format::Bgra8 => CudaFormat::PrBgra8,
            Format::Argb8 => CudaFormat::PrArgb8,
            _ => return None,
        };
        Some(software::HostLayout {
            rect: layout.rect,
            stride: layout.stride,
            upside_down: layout.upside_down,
            format,
        })
    };
    let (Some(source_cuda), Some(target_cuda)) = (layout(source_layout), layout(target_layout))
    else {
        return Ok(false);
    };

    input.interact().abort()?;
    #[cfg(feature = "benchmark")]
    let started = std::time::Instant::now();
    let mut timings = software::Timings::default();
    let attempted = match renderer.lock() {
        Ok(mut renderer) => {
            input.interact().abort()?;
            renderer.render(
                source_cuda,
                source.buffer(),
                target_cuda,
                output.buffer_mut(),
                plan,
                &mut timings,
            )
        }
        Err(error) => Err(error),
    };
    #[cfg(feature = "benchmark")]
    {
        let status = if attempted.is_ok() { "ok" } else { "fallback" };
        crate::benchmark::event(
            "cpu_callback_cuda",
            format_args!(
                "clip_s={:.6}\twidth={}\theight={}\tactive_transforms={}\tinput_format={:?}\toutput_format={:?}\tupload_us={}\tkernel_us={}\tdownload_us={}\ttotal_us={}\tstatus={status}\tresult={attempted:?}",
                seconds(input),
                output.width(),
                output.height(),
                plan.transforms().len(),
                source_cuda.format,
                target_cuda.format,
                timings.upload_us,
                timings.kernel_us,
                timings.download_us,
                started.elapsed().as_micros(),
            ),
        );
    }
    input.interact().abort()?;
    #[cfg(feature = "benchmark")]
    if attempted.is_ok()
        && crate::benchmark::take_comparison_frame(output.width(), output.height(), seconds(input))
    {
        compare_software_cuda_frame(
            input,
            source_layout,
            source.buffer(),
            target_layout,
            output.buffer(),
            plan,
        )?;
    }
    Ok(attempted.is_ok())
}

#[cfg(all(windows, feature = "cuda", feature = "benchmark"))]
fn compare_software_cuda_frame(
    input: ae::InData,
    source_layout: Layout,
    source: &[u8],
    target_layout: Layout,
    actual: &[u8],
    plan: &RenderPlan,
) -> Result<(), ae::Error> {
    let mut reference = Vec::new();
    let started = std::time::Instant::now();
    let rendered = reference
        .try_reserve_exact(actual.len())
        .map_err(|_| ae::Error::OutOfMemory)
        .and_then(|_| {
            reference.resize(actual.len(), 0);
            render_pixels_into(
                input,
                source_layout,
                source,
                target_layout,
                &mut reference,
                plan,
            )
        });
    let reference_us = started.elapsed().as_micros();
    if let Err(error) = rendered {
        crate::benchmark::event(
            "cpu_callback_cuda_compare",
            format_args!(
                "clip_s={:.6}\tstatus=error\treference_us={reference_us}\tresult={error:?}",
                seconds(input)
            ),
        );
        return Err(error);
    }

    let format = target_layout.format;
    let indices = format.indices();
    let size = format.bytes_per_pixel();
    let raw_component = |pixel: &[u8], index: usize| match format {
        Format::Argb8 | Format::Bgra8 => f64::from(pixel[index]),
        Format::Argb16 => f64::from(u16::from_ne_bytes(
            pixel[index * 2..index * 2 + 2].try_into().unwrap(),
        )),
        Format::Argb32 | Format::Bgra32 => f64::from(f32::from_ne_bytes(
            pixel[index * 4..index * 4 + 4].try_into().unwrap(),
        )),
    };
    let mut different_pixels = 0;
    let mut max_diff_rgba = [0.0_f64; 4];
    let row_size = target_layout.rect.width() as usize * size;
    for y in target_layout.rect.top..target_layout.rect.bottom {
        let start = target_layout.row(y);
        let row = start..start + row_size;
        for (gpu, cpu) in actual[row.clone()]
            .chunks_exact(size)
            .zip(reference[row].chunks_exact(size))
        {
            let mut different = false;
            for (channel, index) in indices.into_iter().enumerate() {
                let a = raw_component(gpu, index);
                let b = raw_component(cpu, index);
                if a != b && a.to_bits() != b.to_bits() {
                    different = true;
                    let diff = if a.is_finite() && b.is_finite() {
                        (a - b).abs()
                    } else {
                        f64::INFINITY
                    };
                    max_diff_rgba[channel] = max_diff_rgba[channel].max(diff);
                }
            }
            different_pixels += usize::from(different);
        }
    }
    let unit = if size == 16 { "float" } else { "code_value" };
    crate::benchmark::event(
        "cpu_callback_cuda_compare",
        format_args!(
            "clip_s={:.6}\twidth={}\theight={}\tactive_transforms={}\tformat={format:?}\tunit={unit}\treference_us={reference_us}\tmax_diff_rgba={max_diff_rgba:?}\tdifferent_pixels={different_pixels}\tstatus=ok",
            seconds(input),
            target_layout.rect.width(),
            target_layout.rect.height(),
            plan.transforms().len(),
        ),
    );
    Ok(())
}

fn render(
    input: ae::InData,
    source: &ae::Layer,
    output: &mut ae::Layer,
    plan: &RenderPlan,
) -> Result<(), ae::Error> {
    #[cfg(all(windows, feature = "benchmark"))]
    if input.is_premiere() {
        let started = std::time::Instant::now();
        let result = render_pixels(input, source, output, plan);
        let pixels_us = started.elapsed().as_micros();
        crate::benchmark::event(
            "cpu_render",
            format_args!(
                "clip_s={:.6}\twidth={}\theight={}\tactive_transforms={}\tidentity={}\tpixels_us={}\tresult={:?}",
                seconds(input),
                output.width(),
                output.height(),
                plan.transforms().len(),
                plan.identity(),
                pixels_us,
                result
            ),
        );
        return result;
    }
    render_pixels(input, source, output, plan)
}

fn render_pixels(
    input: ae::InData,
    source: &ae::Layer,
    output: &mut ae::Layer,
    plan: &RenderPlan,
) -> Result<(), ae::Error> {
    if output.width() == 0 || output.height() == 0 {
        return Ok(());
    }
    let destination = Layout::new(input, output)?;
    let output_bytes = output.buffer_mut();
    if source.width() == 0 || source.height() == 0 {
        output_bytes.fill(0);
        return Ok(());
    }
    let source_layout = Layout::new(input, source)?;
    render_pixels_into(
        input,
        source_layout,
        source.buffer(),
        destination,
        output_bytes,
        plan,
    )
}

fn render_pixels_into(
    input: ae::InData,
    source_layout: Layout,
    source_bytes: &[u8],
    destination: Layout,
    output_bytes: &mut [u8],
    plan: &RenderPlan,
) -> Result<(), ae::Error> {
    let identity = plan.identity() && source_layout.format == destination.format;
    let pixel_size = destination.format.bytes_per_pixel();
    let read = |x, y| {
        source_layout.range(x, y).map_or([0.0; 4], |range| {
            source_layout.format.decode(&source_bytes[range])
        })
    };
    let frame = plan.frame();
    let intermediate = plan
        .blur_intermediate_bounds(destination.rect)
        .map(|rect| {
            let count = (rect.width() as usize)
                .checked_mul(rect.height() as usize)
                .ok_or(ae::Error::OutOfMemory)?;
            let mut pixels = Vec::new();
            pixels
                .try_reserve_exact(count)
                .map_err(|_| ae::Error::OutOfMemory)?;
            for y in rect.top..rect.bottom {
                if (y - rect.top) % 32 == 0 {
                    input.interact().abort()?;
                }
                for x in rect.left..rect.right {
                    pixels.push(frame.blur_intermediate_pixel(x, y, &read));
                }
            }
            Ok::<_, ae::Error>((rect, pixels))
        })
        .transpose()?;
    let intermediate = intermediate
        .as_ref()
        .map(|(rect, pixels)| (*rect, pixels.as_slice()));
    for y in destination.rect.top..destination.rect.bottom {
        if (y - destination.rect.top) % 32 == 0 {
            input.interact().abort()?;
        }
        let offset = destination.row(y);
        let row_size = destination.rect.width() as usize * pixel_size;
        for (index, pixel) in output_bytes[offset..offset + row_size]
            .chunks_exact_mut(pixel_size)
            .enumerate()
        {
            let x = destination.rect.left + index as i32;
            if identity {
                if let Some(range) = source_layout.range(x, y) {
                    pixel.copy_from_slice(&source_bytes[range]);
                } else {
                    pixel.fill(0);
                }
            } else {
                destination
                    .format
                    .encode(plan.pixel_with_blur(x, y, read, intermediate), pixel);
            }
        }
    }
    Ok(())
}

#[cfg(all(test, windows, feature = "cuda", feature = "benchmark"))]
mod tests {
    use super::*;

    #[test]
    fn cpu_reference_comparison_propagates_host_cancellation() {
        unsafe extern "C" fn abort(_: ae::sys::PF_ProgPtr) -> ae::sys::PF_Err {
            ae::sys::PF_Interrupt_CANCEL as _
        }

        // SDK の入力構造体では 0 が未設定、コールバックの None を表す。
        let mut raw: ae::sys::PF_InData = unsafe { std::mem::zeroed() };
        raw.inter.abort = Some(abort);
        let input = ae::InData::from_raw(&raw);
        let rect = Rect {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        let layout = Layout {
            rect,
            stride: 4,
            upside_down: false,
            format: Format::Bgra8,
        };
        let plan = Settings::default().prepare_frame(0.0, rect, [1.0; 2], [1.0; 2], None, &[]);
        let source = [4, 3, 2, 255];
        let output = [8, 6, 4, 255];
        assert!(matches!(
            compare_software_cuda_frame(input, layout, &source, layout, &output, &plan),
            Err(ae::Error::InterruptCancel)
        ));
    }
}
