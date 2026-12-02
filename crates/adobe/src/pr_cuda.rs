#[cfg(feature = "benchmark")]
use crate::benchmark;
use crate::{controls, cuda};
use kinejolt_core::Rect;
use premiere::{self as pr, sys};
use std::panic::{AssertUnwindSafe, catch_unwind};

#[unsafe(no_mangle)]
#[allow(non_snake_case)]
extern "C" fn xGPUFilterEntry(
    version: u32,
    index: *mut i32,
    startup: sys::prBool,
    _: sys::piSuitesPtr,
    filter: *mut sys::PrGPUFilter,
    info: *mut sys::PrGPUFilterInfo,
) -> sys::prSuiteError {
    let status = boundary(|| {
        if startup == 0 {
            return Ok(());
        }
        if index.is_null()
            || filter.is_null()
            || info.is_null()
            || version < sys::PrSDKGPUFilterInterfaceVersion
            || unsafe { *index } != 0
        {
            return Err(pr::Error::InvalidParms);
        }
        unsafe {
            *filter = sys::PrGPUFilter {
                CreateInstance: Some(create),
                DisposeInstance: Some(dispose),
                GetFrameDependencies: Some(dependencies),
                Precompute: None,
                Render: Some(render),
            };
            (*info).outInterfaceVersion = sys::PrSDKGPUFilterInterfaceVersion;
            // NULL の Match Name は、この DLL の PiPL に登録したソフトウェア効果を指す。
            (*info).outMatchName = std::mem::zeroed();
        }
        Ok(())
    });
    #[cfg(feature = "benchmark")]
    benchmark::event(
        "gpu_entry",
        format_args!("startup={startup}\tversion={version}\tstatus={status}"),
    );
    status
}

fn boundary(operation: impl FnOnce() -> Result<(), pr::Error>) -> sys::prSuiteError {
    match catch_unwind(AssertUnwindSafe(operation)) {
        Ok(Ok(())) => sys::suiteError_NoError,
        Ok(Err(error)) => error as sys::prSuiteError,
        Err(_) => sys::suiteError_Fail,
    }
}

fn pica(suites: sys::piSuitesPtr) -> Result<pr::PicaBasicSuite, pr::Error> {
    let suites = unsafe { suites.as_ref() }.ok_or(pr::Error::InvalidParms)?;
    let utility = unsafe { suites.utilFuncs.as_ref() }.ok_or(pr::Error::InvalidParms)?;
    let get = utility.getSPBasicSuite.ok_or(pr::Error::NotImplemented)?;
    let basic = unsafe { get() };
    if basic.is_null() {
        return Err(pr::Error::NotImplemented);
    }
    Ok(pr::PicaBasicSuite::from_sp_basic_suite_raw(basic))
}

unsafe extern "C" fn create(pointer: *mut sys::PrGPUFilterInstance) -> sys::prSuiteError {
    #[cfg(feature = "benchmark")]
    let mut stage = "instance";
    let status = boundary(|| {
        let instance = unsafe { pointer.as_mut() }.ok_or(pr::Error::InvalidParms)?;
        #[cfg(feature = "benchmark")]
        {
            stage = "device_info";
        }
        let _pica = pica(instance.piSuites)?;
        let gpu = pr::suites::GPUDevice::new()?;
        let device_index = instance.inDeviceIndex;
        let device = gpu.device_info(device_index)?;
        let framework = device.outDeviceFramework;
        let eligible = device.outMeetsMinimumRequirementsForAcceleration;
        #[cfg(feature = "benchmark")]
        {
            stage = "device_check";
            benchmark::event(
                "gpu_device",
                format_args!(
                    "index={}\tframework={}\tcuda_framework={}\teligible={}",
                    device_index,
                    framework,
                    sys::PrGPUDeviceFramework_PrGPUDeviceFramework_CUDA,
                    eligible
                ),
            );
        }
        if framework != sys::PrGPUDeviceFramework_PrGPUDeviceFramework_CUDA || eligible == 0 {
            return Err(pr::Error::NotImplemented);
        }
        // CreateInstance で断ると対象ノードをソフトウェア経路で描画する。
        #[cfg(feature = "benchmark")]
        {
            stage = "load_cuda";
        }
        let kernel = cuda::Kernel::load(device.outContextHandle, device.outCommandQueueHandle)
            .map_err(pr_error)?;
        instance.ioPrivatePluginData = Box::into_raw(Box::new(kernel)).cast();
        instance.outIsRealtime = 0;
        Ok(())
    });
    #[cfg(feature = "benchmark")]
    benchmark::event("gpu_create", format_args!("stage={stage}\tstatus={status}"));
    status
}

unsafe extern "C" fn dispose(pointer: *mut sys::PrGPUFilterInstance) -> sys::prSuiteError {
    boundary(|| {
        let instance = unsafe { pointer.as_mut() }.ok_or(pr::Error::InvalidParms)?;
        let data = instance.ioPrivatePluginData;
        instance.ioPrivatePluginData = std::ptr::null_mut();
        if !data.is_null() {
            unsafe { drop(Box::from_raw(data.cast::<cuda::Kernel>())) };
        }
        Ok(())
    })
}

unsafe extern "C" fn dependencies(
    _: *mut sys::PrGPUFilterInstance,
    _: *const sys::PrGPUFilterRenderParams,
    _: *mut i32,
    _: *mut sys::PrGPUFilterFrameDependency,
) -> sys::prSuiteError {
    // 現在のフレームはホストが暗黙に渡す。
    sys::suiteError_NotImplemented
}

unsafe extern "C" fn render(
    pointer: *mut sys::PrGPUFilterInstance,
    parameters: *const sys::PrGPUFilterRenderParams,
    frames: *const sys::PPixHand,
    count: sys::csSDK_size_t,
    out: *mut sys::PPixHand,
) -> sys::prSuiteError {
    #[cfg(feature = "benchmark")]
    let mut trace = benchmark::CudaFrame::new();
    let status = boundary(|| {
        let instance = unsafe { pointer.as_ref() }.ok_or(pr::Error::InvalidParms)?;
        if count == 0 || parameters.is_null() || frames.is_null() || out.is_null() {
            return Err(pr::Error::InvalidParms);
        }
        let kernel = unsafe { instance.ioPrivatePluginData.cast::<cuda::Kernel>().as_ref() }
            .ok_or(pr::Error::NotImplemented)?;
        let _pica = pica(instance.piSuites)?;
        let frame = unsafe { *frames };
        let ppix = pr::suites::PPix::new()?;
        let gpu = pr::suites::GPUDevice::new()?;
        let video = pr::suites::VideoSegment::new()?;
        let render = pr::RenderParams::from_raw(parameters);
        let time = render.clip_time();
        #[cfg(feature = "benchmark")]
        {
            trace.stage = "read_params";
        }
        let tick_rate = pr::suites::Time::new()?.ticks_per_second()?;
        if tick_rate <= 0 {
            return Err(pr::Error::InvalidParms);
        }
        let param = |id: controls::Id, time| {
            let index = id.parameter_index() as i32 - 1;
            let value = match video.param(instance.inNodeID, index, time)? {
                pr::Param::Int8(value) => f64::from(value),
                pr::Param::Int16(value) => f64::from(value),
                pr::Param::Int32(value) => f64::from(value),
                pr::Param::Bool(value) => f64::from(u8::from(value)),
                pr::Param::Float32(value) => f64::from(value),
                pr::Param::Float64(value) => value,
                _ => return Err(pr::Error::InvalidParms),
            };
            Ok(controls::premiere_gpu_value(id, value))
        };
        let settings = controls::read(|id| param(id, time))?;
        let follow = settings.follows_slide().then(|| {
            controls::follow_sample_ticks(time, tick_rate as u64).map(|ticks| {
                let seconds = ticks as f64 / tick_rate as f64;
                controls::read_slide_sample(seconds, |id| param(id, ticks))
                    .unwrap_or_else(|_| settings.slide_sample(seconds))
            })
        });
        let seconds = time as f64 / tick_rate as f64;
        #[cfg(feature = "benchmark")]
        {
            trace.clip_s = seconds;
            trace.stage = "read_shutter";
        }
        #[cfg(feature = "benchmark")]
        let shutter_started = std::time::Instant::now();
        let shutter = controls::shutter_samples(
            &settings,
            render.render_ticks_per_frame() as f64,
            |id| param(id, time),
            |offset| {
                let ticks = time
                    .checked_add(offset.round() as i64)
                    .ok_or(pr::Error::InvalidParms)?;
                controls::read_transform_sample(seconds + offset / tick_rate as f64, |id| {
                    param(id, ticks)
                })
            },
        )?;
        #[cfg(feature = "benchmark")]
        {
            trace.shutter_us = shutter_started.elapsed().as_micros();
            trace.sampled_transforms = shutter.len();
            trace.stage = "pixel_format";
        }
        let sampled = controls::SampledFrame {
            settings,
            seconds,
            follow,
            shutter,
        };
        let format = ppix.pixel_format(frame)?;
        #[cfg(feature = "benchmark")]
        {
            trace.format = Some(format as u32);
        }
        let cuda_format = match format {
            pr::PixelFormat::GpuBgra4444_32f => cuda::Format::PrBgraF32,
            pr::PixelFormat::GpuBgra4444_16f => cuda::Format::PrBgraF16,
            _ => return Err(pr::Error::NotImplemented),
        };
        let bounds = ppix.bounds(frame)?;
        let rect = Rect {
            left: 0,
            top: 0,
            right: bounds.right - bounds.left,
            bottom: bounds.bottom - bounds.top,
        };
        let (x, y) = render.downsample_factor();
        let scale = [x, y].map(preview_multiplier);
        // 入力 PPix の全寸法をプレビュー倍率で戻し、px と同じ座標系に揃える。
        let plan = sampled.prepare(rect, rect.unscaled_size(scale), scale);
        #[cfg(feature = "benchmark")]
        {
            trace.width = rect.width();
            trace.height = rect.height();
            trace.active_transforms = plan.transforms().len();
            trace.identity = plan.identity();
            trace.stage = "gpu_buffers";
        }
        let make_image = |frame| {
            cuda::Image::new(
                gpu.gpu_ppix_data(frame)?,
                i64::from(ppix.row_bytes(frame)?),
                rect,
                cuda_format,
            )
            .map_err(pr_error)
        };
        let input = make_image(frame)?;
        let (par_num, par_den) = ppix.pixel_aspect_ratio(frame)?;
        let output = gpu.create_gpu_ppix(
            instance.inDeviceIndex,
            format,
            rect.width(),
            rect.height(),
            par_num as i32,
            par_den as i32,
            render.render_field_type(),
        )?;
        let result = make_image(output).and_then(|image| {
            #[cfg(feature = "benchmark")]
            let started = {
                trace.stage = "gpu_dispatch";
                std::time::Instant::now()
            };
            let result = kernel.render(input, image, &plan).map_err(pr_error);
            #[cfg(feature = "benchmark")]
            {
                trace.pixels_us = started.elapsed().as_micros();
            }
            result
        });
        if result.is_err() {
            let _ = ppix.dispose(output);
        } else {
            unsafe { *out = output };
        }
        result
    });
    #[cfg(feature = "benchmark")]
    trace.finish(status);
    status
}

fn pr_error(error: cuda::Failure) -> pr::Error {
    #[cfg(feature = "benchmark")]
    benchmark::event("gpu_driver_error", format_args!("error={error:?}"));
    error.report();
    pr::Error::Fail
}

fn preview_multiplier(factor: f32) -> f32 {
    // Premiere は入力寸法を GPU 描画寸法で割った係数を渡す。
    if factor.is_finite() && factor > 0.0 {
        factor.recip()
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinejolt_core::{Edge, Mode, Settings, SlideDistance};

    #[test]
    fn preview_uses_the_ratio_of_rendered_pixels_to_source_pixels() {
        let mut settings = Settings::default();
        settings.motion.mode = Mode::Static;
        settings.edge = Edge::Transparent;
        settings.slide.value.distance = SlideDistance::Pixels([0.0, 22.0]);
        let read = |_, y| [y as f32, 0.0, 0.0, 1.0];
        for (factor, height, y) in [(2.0, 48, 11), (1.0, 96, 22), (0.5, 192, 44)] {
            let bounds = Rect {
                left: 0,
                top: 0,
                right: 8,
                bottom: height,
            };
            let plan = settings.prepare(0.0, bounds, [1.0, preview_multiplier(factor)]);
            assert_eq!(plan.pixel(1, y - 1, read), [0.0; 4]);
            assert_eq!(plan.pixel(1, y + 1, read), [1.0, 0.0, 0.0, 1.0]);
        }
    }
}
