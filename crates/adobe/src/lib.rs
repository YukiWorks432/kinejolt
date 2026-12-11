use after_effects as ae;

#[cfg(all(windows, feature = "cuda"))]
mod ae_cuda;
#[cfg(feature = "benchmark")]
mod benchmark;
mod controls;
mod cpu;
#[cfg(all(windows, feature = "cuda"))]
use kinejolt_cuda as cuda;
mod locale;
mod motion_context;
#[cfg(all(windows, feature = "cuda"))]
mod pr_cuda;
mod time_graph;

use controls::Id;
use motion_context::MotionContext;

#[derive(Default)]
struct Plugin {
    id: std::sync::OnceLock<ae::aegp::PluginId>,
    renderer: kinejolt_wgpu::Renderer,
}

ae::define_effect!(Plugin, (), Id);

#[unsafe(no_mangle)]
#[allow(non_snake_case)]
unsafe extern "C" fn PluginMain(
    cmd: ae::sys::PF_Cmd,
    input: *mut ae::sys::PF_InData,
    output: *mut ae::sys::PF_OutData,
    params: *mut *mut ae::sys::PF_ParamDef,
    layer: *mut ae::sys::PF_LayerDef,
    extra: *mut std::ffi::c_void,
) -> ae::sys::PF_Err {
    unsafe { EffectMain(cmd, input, output, params, layer, extra) }
}

impl AdobePluginGlobal for Plugin {
    fn params_setup(
        &self,
        params: &mut ae::Parameters<Id>,
        input: ae::InData,
        _: ae::OutData,
    ) -> Result<(), ae::Error> {
        let graph = unsafe { (*input.as_ptr()).inter.register_ui.is_some() }
            && input
                .interact()
                .register_ui(ae::CustomUIInfo::new().events(ae::CustomEventFlags::EFFECT))
                .is_ok();
        controls::register(params, input, graph)
    }

    fn handle_command(
        &self,
        command: ae::Command,
        input: ae::InData,
        mut output: ae::OutData,
        params: &mut ae::Parameters<Id>,
    ) -> Result<(), ae::Error> {
        match command {
            ae::Command::GlobalSetup if input.is_premiere() => {
                #[cfg(all(windows, feature = "benchmark"))]
                benchmark::event(
                    "premiere_setup",
                    format_args!("cuda_build={}", cfg!(feature = "cuda")),
                );
                let suite = ae::pf::suites::PixelFormat::new()?;
                suite.clear_supported_pixel_formats(input.effect_ref())?;
                suite.add_supported_pixel_format(
                    input.effect_ref(),
                    ae::pr::PixelFormat::Bgra4444_32f,
                )?;
                suite.add_supported_pixel_format(
                    input.effect_ref(),
                    ae::pr::PixelFormat::Bgra4444_8u,
                )?;
                input
                    .effect()
                    .effect_wants_checked_out_frames_to_match_render_pixel_format()?;
            }
            ae::Command::GlobalSetup => {
                if let Ok(suite) = ae::aegp::suites::Utility::new()
                    && let Ok(id) = suite.register_with_aegp("Kinejolt")
                {
                    let _ = self.id.set(id);
                }
            }
            ae::Command::About => {
                output.set_return_msg(concat!("Kinejolt ", env!("CARGO_PKG_VERSION")))
            }
            ae::Command::Render {
                in_layer,
                mut out_layer,
            } => {
                let motion = MotionContext::read(input, params, self.id.get().copied())?;
                cpu::classic(
                    input,
                    &in_layer,
                    &mut out_layer,
                    motion,
                    params,
                    &self.renderer,
                )?;
            }
            ae::Command::SmartPreRender { mut extra } => {
                let motion = MotionContext::read(input, params, self.id.get().copied())?;
                cpu::pre_render(input, &mut extra, motion, params)?;
                #[cfg(all(windows, feature = "cuda"))]
                let possible = ae_cuda::possible(&extra);
                #[cfg(not(all(windows, feature = "cuda")))]
                let possible = false;
                extra.set_gpu_render_possible(possible);
            }
            ae::Command::SmartRender { extra } => {
                cpu::smart(input, &extra, &self.renderer)?;
            }
            #[cfg(all(windows, feature = "cuda"))]
            ae::Command::GpuDeviceSetup { mut extra } => {
                ae_cuda::setup(input, &mut output, &mut extra)
            }
            #[cfg(all(windows, feature = "cuda"))]
            ae::Command::GpuDeviceSetdown { extra } => ae_cuda::teardown(&extra),
            #[cfg(all(windows, feature = "cuda"))]
            ae::Command::SmartRenderGpu { extra } => ae_cuda::render(input, &extra)?,
            ae::Command::UserChangedParam { param_index } => {
                let beat_origin = if params.index(Id::SetBeatOrigin) == Some(param_index) {
                    Some(MotionContext::read(input, params, self.id.get().copied())?.seconds)
                } else {
                    None
                };
                controls::parameter_changed(params, param_index, beat_origin)?;
                if controls::may_change_visibility(param_index) {
                    controls::visibility(params, input, self.id.get().copied())?;
                }
                time_graph::refresh(params, input);
            }
            ae::Command::Event { mut extra } => {
                let _ = time_graph::event(input, params, &mut extra, self.id.get().copied());
            }
            ae::Command::UpdateParamsUi => {
                time_graph::refresh(params, input);
                controls::visibility(params, input, self.id.get().copied())?;
            }
            _ => {}
        }
        Ok(())
    }
}
