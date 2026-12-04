use crate::{ae, cpu, cuda};

pub(crate) fn setup(
    input: ae::InData,
    output: &mut ae::OutData,
    extra: &mut ae::GpuDeviceSetupExtra,
) {
    if extra.what_gpu() != ae::GpuFramework::Cuda {
        return;
    }
    let Ok(suite) = ae::pf::suites::GPUDevice::new() else {
        return;
    };
    let Ok(device) = suite.device_info(input.effect_ref(), extra.device_index()) else {
        return;
    };
    if device.compatibleB == 0 {
        return;
    }
    // AE が対象コンテキストと CUDA ストリームを所有する。
    match unsafe { cuda::Kernel::load(device.contextPV, device.command_queuePV) } {
        Ok(kernel) => {
            unsafe { (*extra.as_ref().output).gpu_data = Box::into_raw(Box::new(kernel)).cast() };
            output.set_out_flag2(ae::OutFlags2::SupportsGpuRenderF32, true);
        }
        Err(error) => crate::ae::log::warn!("Kinejolt CUDA: {error}"),
    }
}

pub(crate) fn teardown(extra: &ae::GpuDeviceSetdownExtra) {
    let slot = unsafe { &mut (*extra.as_ref().input).gpu_data };
    if !slot.is_null() {
        let pointer = std::mem::replace(slot, std::ptr::null_mut());
        unsafe { drop(Box::from_raw(pointer.cast::<cuda::Kernel>())) };
    }
}

pub(crate) fn possible(extra: &ae::PreRenderExtra) -> bool {
    extra.what_gpu() == ae::GpuFramework::Cuda
        && !unsafe { (*extra.as_ref().input).gpu_data }.is_null()
}

pub(crate) fn render(input: ae::InData, extra: &ae::SmartRenderExtra) -> Result<(), ae::Error> {
    let pointer = unsafe { (*extra.as_ref().input).gpu_data }.cast::<cuda::Kernel>();
    let kernel = unsafe { pointer.as_ref() }.ok_or(ae::Error::BadCallbackParameter)?;
    cpu::smart_worlds(extra, |source, output, plan| {
        let suite = ae::pf::suites::GPUDevice::new()?;
        let image = |world: &mut ae::Layer| {
            let rect = cpu::rectangle(world)?;
            let stride = world.row_bytes() as i64;
            let data = suite.gpu_world_data(input.effect_ref(), world)?;
            unsafe { cuda::Image::new(data, stride, rect, cuda::Format::AeBgraF32) }
                .map_err(adobe_error)
        };
        let source = image(source)?;
        let output = image(output)?;
        // GPU コールバックでは SDK が GPU 上の入出力を渡す。
        // CPU メモリへの再チェックアウトは Smart Render で呼ばれたときに行う。
        let result = unsafe { kernel.render(source, output, plan) };
        #[cfg(feature = "benchmark")]
        crate::benchmark::event(
            "native_cuda",
            format_args!("host=after-effects\tresult={result:?}"),
        );
        result.map_err(adobe_error)
    })
}

fn adobe_error(error: cuda::Failure) -> ae::Error {
    crate::ae::log::warn!("Kinejolt CUDA: {error}");
    ae::Error::BadCallbackParameter
}
