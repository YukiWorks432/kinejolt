#![cfg(any(windows, target_os = "macos"))]

use kinejolt_core::{
    FramePlan, Rect, RenderPlan, Shutter, Transform,
    cpu::{Format, Layout},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use wgpu::{Buffer, BufferUsages, Device, ErrorFilter};

type Result<T> = std::result::Result<T, String>;

#[derive(Default)]
pub struct Renderer {
    state: Mutex<Option<Result<Context>>>,
    gpu_timestamps: bool,
}

#[derive(Default)]
pub struct Timings {
    pub submit_us: u128,
    pub wait_us: u128,
    pub copy_out_us: u128,
    pub gpu_draw_us: Option<f64>,
}

enum InitError {
    Unavailable(String),
    Retry(String),
}

impl Renderer {
    pub fn with_gpu_timestamps() -> Self {
        Self {
            gpu_timestamps: true,
            ..Self::default()
        }
    }

    pub fn render(
        &self,
        source_layout: Layout,
        source: &[u8],
        target_layout: Layout,
        target: &mut [u8],
        plan: &RenderPlan,
    ) -> Result<()> {
        self.render_inner(source_layout, source, target_layout, target, plan, None)
    }

    pub fn render_timed(
        &self,
        source_layout: Layout,
        source: &[u8],
        target_layout: Layout,
        target: &mut [u8],
        plan: &RenderPlan,
    ) -> Result<Timings> {
        let mut timings = Timings::default();
        self.render_inner(
            source_layout,
            source,
            target_layout,
            target,
            plan,
            Some(&mut timings),
        )?;
        Ok(timings)
    }

    fn render_inner(
        &self,
        source_layout: Layout,
        source: &[u8],
        target_layout: Layout,
        target: &mut [u8],
        plan: &RenderPlan,
        timings: Option<&mut Timings>,
    ) -> Result<()> {
        let mut state = self.state.lock().map_err(|error| error.to_string())?;
        if state
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .is_some_and(|context| context.lost.load(Ordering::Acquire))
        {
            *state = None;
        }
        if state.is_none() {
            *state = Some(match Context::new(self.gpu_timestamps) {
                Ok(context) => Ok(context),
                // GPU がない環境ではフレームごとの探索を避ける。
                Err(InitError::Unavailable(error)) => Err(error),
                Err(InitError::Retry(error)) => return Err(error),
            });
        }
        state
            .as_mut()
            .unwrap()
            .as_mut()
            .map_err(|error| error.clone())?
            .render(source_layout, source, target_layout, target, plan, timings)
    }

    pub fn adapter(&self) -> Option<wgpu::AdapterInfo> {
        let state = self.state.lock().ok()?;
        Some(state.as_ref()?.as_ref().ok()?.adapter.clone())
    }
}

struct Context {
    device: Device,
    queue: wgpu::Queue,
    adapter: wgpu::AdapterInfo,
    layout: wgpu::BindGroupLayout,
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    blur: Option<wgpu::ComputePipeline>,
    render: [Option<wgpu::ComputePipeline>; 2],
    lost: Arc<AtomicBool>,
    buffers: Option<Buffers>,
    gpu_timer: Option<GpuTimer>,
}

impl Context {
    fn new(gpu_timestamps: bool) -> std::result::Result<Self, InitError> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = if cfg!(windows) {
            wgpu::Backends::VULKAN
        } else {
            wgpu::Backends::METAL
        };
        let instance = wgpu::Instance::new(descriptor);
        let adapter = block(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|error| {
            if matches!(error, wgpu::RequestAdapterError::NotFound { .. }) {
                InitError::Unavailable(error.to_string())
            } else {
                InitError::Retry(error.to_string())
            }
        })?;
        let info = adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu {
            return Err(InitError::Unavailable(
                "wgpu に対応するハードウェア GPU が見つかりません".into(),
            ));
        }
        let limits = adapter.limits();
        let required_features = if gpu_timestamps {
            adapter.features() & wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = block(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Kinejolt"),
            required_features,
            required_limits: wgpu::Limits {
                max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
                max_buffer_size: limits.max_buffer_size,
                ..Default::default()
            },
            ..Default::default()
        }))
        .map_err(|error| InitError::Retry(error.to_string()))?;
        let lost = Arc::new(AtomicBool::new(false));
        let callback = lost.clone();
        device.set_device_lost_callback(move |_, _| callback.store(true, Ordering::Release));

        let (layout, pipeline_layout, shader, gpu_timer) = scoped(&device, || {
            let entries = [true, false, false, true].map(|read_only| wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            });
            let entries = std::array::from_fn::<_, 4, _>(|i| wgpu::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: entries[i],
                count: None,
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Kinejolt buffers"),
                entries: &entries,
            });
            let shared = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kinejolt"),
                source: wgpu::ShaderSource::Wgsl(include_str!("render.wgsl").into()),
            });
            let gpu_timer = required_features
                .contains(wgpu::Features::TIMESTAMP_QUERY)
                .then(|| GpuTimer::new(&device));
            Ok((layout, shared, shader, gpu_timer))
        })
        .map_err(InitError::Retry)?;
        Ok(Self {
            device,
            queue,
            adapter: info,
            layout,
            shader,
            pipeline_layout,
            blur: None,
            render: [None, None],
            lost,
            buffers: None,
            gpu_timer,
        })
    }

    fn render(
        &mut self,
        source_layout: Layout,
        source: &[u8],
        target_layout: Layout,
        target: &mut [u8],
        plan: &RenderPlan,
        mut timings: Option<&mut Timings>,
    ) -> Result<()> {
        let (source_pitch, source_size) = image_size(source_layout, source.len())?;
        let (target_pitch, target_size) = image_size(target_layout, target.len())?;
        let intermediate = plan.blur_intermediate_bounds(target_layout.rect);
        let blur_size = match intermediate {
            Some(rect) => checked_size(rect, 16)?.1,
            None => 16,
        };
        let sizes = [source_size, target_size, blur_size];
        let limits = self.device.limits();
        let max_bytes = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        if sizes.iter().any(|&size| size as u64 > max_bytes) {
            return Err("wgpu のバッファ上限を超えています".into());
        }
        let args = frame_words(source_layout, target_layout, intermediate, plan)?;
        let device = &self.device;
        let has_blur = plan.frame().blur != [0.0; 4];
        let render = &mut self.render[usize::from(has_blur)];
        if render.is_none() {
            let constants = [("HAS_BLUR", f64::from(u8::from(has_blur)))];
            *render = Some(scoped(device, || {
                Ok(compute_pipeline(
                    device,
                    &self.pipeline_layout,
                    &self.shader,
                    "render_frame",
                    &constants,
                ))
            })?);
        }
        if intermediate.is_some() && self.blur.is_none() {
            self.blur = Some(scoped(device, || {
                Ok(compute_pipeline(
                    device,
                    &self.pipeline_layout,
                    &self.shader,
                    "first_pass",
                    &[],
                ))
            })?);
        }

        let gpu_timer = self.gpu_timer.as_ref().filter(|_| {
            timings.is_some()
                && (target_size as u64)
                    <= limits.max_buffer_size.saturating_sub(GpuTimer::SIZE as u64)
        });
        let readback_size = target_size + gpu_timer.map_or(0, |_| GpuTimer::SIZE);
        let submit_started = timings.is_some().then(Instant::now);
        let result = scoped(device, || {
            if self.buffers.as_ref().is_none_or(|buffers| {
                buffers.sizes.iter().zip(sizes).any(|(&old, new)| old < new)
                    || buffers.readback.size() < readback_size as u64
            }) {
                self.buffers = Some(Buffers::new(
                    device,
                    &self.layout,
                    sizes,
                    readback_size,
                    args.len() * 4,
                ));
            }
            let buffers = self.buffers.as_ref().unwrap();
            if !source_layout.upside_down && source_pitch == source_layout.stride {
                self.queue
                    .write_buffer(&buffers.source, 0, &source[..source_size]);
            } else {
                let mut packed = self
                    .queue
                    .write_buffer_with(
                        &buffers.source,
                        0,
                        wgpu::BufferSize::new(source_size as u64).unwrap(),
                    )
                    .ok_or("wgpu の入力転送用領域を確保できません")?;
                for i in 0..source_layout.rect.height() as usize {
                    let offset = source_layout.row(source_layout.rect.top + i as i32);
                    let start = i * source_pitch;
                    packed
                        .slice(start..start + source_pitch)
                        .copy_from_slice(&source[offset..offset + source_pitch]);
                }
            }
            self.queue
                .write_buffer(&buffers.parameters, 0, bytemuck::cast_slice(&args));

            let mut encoder = device.create_command_encoder(&Default::default());
            if let Some(rect) = intermediate {
                dispatch(
                    &mut encoder,
                    self.blur.as_ref().unwrap(),
                    &buffers.group,
                    rect,
                    gpu_timer.map(|timer| timer.timestamps(Some(0), None)),
                );
            }
            dispatch(
                &mut encoder,
                render.as_ref().unwrap(),
                &buffers.group,
                target_layout.rect,
                gpu_timer
                    .map(|timer| timer.timestamps(intermediate.is_none().then_some(0), Some(1))),
            );
            encoder.copy_buffer_to_buffer(
                &buffers.output,
                0,
                &buffers.readback,
                0,
                target_size as u64,
            );
            if let Some(timer) = gpu_timer {
                // 画素の直後に計時値を格納し、同じマップで読み戻す。
                encoder.resolve_query_set(&timer.queries, 0..2, &timer.resolved, 0);
                encoder.copy_buffer_to_buffer(
                    &timer.resolved,
                    0,
                    &buffers.readback,
                    target_size as u64,
                    GpuTimer::SIZE as u64,
                );
            }
            let submission = self
                .queue
                .submit([encoder.finish()])
                .ok_or("wgpu の描画コマンドを送信できませんでした")?;
            let wait_started = timings
                .as_deref_mut()
                .zip(submit_started)
                .map(|(timing, start)| {
                    let now = Instant::now();
                    timing.submit_us = now.duration_since(start).as_micros();
                    now
                });
            let slice = buffers.readback.slice(..readback_size as u64);
            let (tx, rx) = mpsc::sync_channel(1);
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(Duration::from_secs(10)),
                })
                .map_err(error_text)?;
            rx.try_recv().map_err(error_text)?.map_err(error_text)?;
            if let Some((timing, start)) = timings.as_deref_mut().zip(wait_started) {
                timing.wait_us = start.elapsed().as_micros();
            }
            Ok(())
        });

        if result.is_err() || self.lost.load(Ordering::Acquire) {
            self.buffers = None;
            result?;
            return Err("wgpu デバイスとの接続が失われました".into());
        }
        let buffers = self.buffers.as_ref().unwrap();
        let copy_started = timings.is_some().then(Instant::now);
        let copied = buffers
            .readback
            .slice(..readback_size as u64)
            .get_mapped_range()
            .map(|mapped| {
                let (pixels, timestamps) = mapped.split_at(target_size);
                for (i, row) in pixels.chunks_exact(target_pitch).enumerate() {
                    let offset = target_layout.row(target_layout.rect.top + i as i32);
                    target[offset..offset + target_pitch].copy_from_slice(row);
                }
                if let Some(timing) = timings.as_deref_mut() {
                    timing.gpu_draw_us = gpu_timer.and_then(|_| {
                        let first = u64::from_le_bytes(timestamps[..8].try_into().unwrap());
                        let last = u64::from_le_bytes(timestamps[8..].try_into().unwrap());
                        last.checked_sub(first).map(|ticks| {
                            ticks as f64 * f64::from(self.queue.get_timestamp_period()) / 1000.0
                        })
                    });
                }
            });
        buffers.readback.unmap();
        if let Some((timing, start)) = timings.zip(copy_started) {
            timing.copy_out_us = start.elapsed().as_micros();
        }
        copied.map_err(error_text)
    }
}

struct GpuTimer {
    queries: wgpu::QuerySet,
    resolved: Buffer,
}

impl GpuTimer {
    const SIZE: usize = size_of::<[u64; 2]>();

    fn new(device: &Device) -> Self {
        Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolved: device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: Self::SIZE as u64,
                usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
        }
    }

    fn timestamps(
        &self,
        start: Option<u32>,
        end: Option<u32>,
    ) -> wgpu::ComputePassTimestampWrites<'_> {
        wgpu::ComputePassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: start,
            end_of_pass_write_index: end,
        }
    }
}

struct Buffers {
    sizes: [usize; 3],
    source: Buffer,
    output: Buffer,
    readback: Buffer,
    parameters: Buffer,
    group: wgpu::BindGroup,
}

impl Buffers {
    fn new(
        device: &Device,
        layout: &wgpu::BindGroupLayout,
        sizes: [usize; 3],
        readback_size: usize,
        parameter_size: usize,
    ) -> Self {
        let buffer = |size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: size as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let source = buffer(sizes[0], BufferUsages::STORAGE | BufferUsages::COPY_DST);
        let output = buffer(sizes[1], BufferUsages::STORAGE | BufferUsages::COPY_SRC);
        let blur = buffer(sizes[2], BufferUsages::STORAGE);
        let readback = buffer(
            readback_size,
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        );
        let parameters = buffer(
            parameter_size,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        );
        let entries = [&source, &output, &blur, &parameters];
        let entries = std::array::from_fn::<_, 4, _>(|i| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: entries[i].as_entire_binding(),
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &entries,
        });
        Self {
            sizes,
            source,
            output,
            readback,
            parameters,
            group,
        }
    }
}

fn compute_pipeline(
    device: &Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    entry: &str,
    constants: &[(&str, f64)],
) -> wgpu::ComputePipeline {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        module: shader,
        entry_point: Some(entry),
        compilation_options: wgpu::PipelineCompilationOptions {
            constants,
            ..Default::default()
        },
        cache: None,
    })
}

fn dispatch(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    group: &wgpu::BindGroup,
    rect: Rect,
    timestamp_writes: Option<wgpu::ComputePassTimestampWrites<'_>>,
) {
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: None,
        timestamp_writes,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.dispatch_workgroups(
        (rect.width() as u32).div_ceil(16),
        (rect.height() as u32).div_ceil(16),
        1,
    );
}

fn frame_words(
    source: Layout,
    target: Layout,
    intermediate: Option<Rect>,
    plan: &RenderPlan,
) -> Result<[u32; 272]> {
    if plan.transforms().len() > Shutter::MAX_SAMPLES as usize {
        return Err("露光のサンプル数が上限を超えています".into());
    }
    fn rect_words(r: Rect) -> [u32; 4] {
        [r.left, r.top, r.right, r.bottom].map(|i| i as u32)
    }
    fn transform_words(t: Transform) -> [u32; 7] {
        let [x, y] = t.slide;
        let [c, sx, sy] = t.inverse_rotation;
        let [ox, oy] = t.transform_offset;
        [x, y, c, sx, sy, ox, oy].map(f32::to_bits)
    }
    fn code(format: Format) -> u32 {
        match format {
            Format::Argb8 => 0,
            Format::Argb16 => 1,
            Format::Argb32 => 2,
            Format::Bgra8 => 3,
            Format::Bgra32 => 4,
        }
    }

    let frame: FramePlan = plan.frame();
    let mut words = [0; 272];
    words[..4].copy_from_slice(&rect_words(source.rect));
    words[4..8].copy_from_slice(&rect_words(target.rect));
    if let Some(rect) = intermediate {
        words[8..12].copy_from_slice(&rect_words(rect));
    }
    words[12..16].copy_from_slice(&[
        code(source.format),
        code(target.format),
        plan.identity() as u32,
        plan.transforms().len() as u32,
    ]);
    words[16..20].copy_from_slice(&rect_words(frame.bounds));
    words[20] = frame.edge;
    words[21..28].copy_from_slice(&transform_words(Transform {
        slide: frame.slide,
        inverse_rotation: frame.inverse_rotation,
        transform_offset: frame.transform_offset,
    }));
    words[28..30].copy_from_slice(&frame.rgb_center.map(f32::to_bits));
    words[30..33].copy_from_slice(&frame.rgb_inverse_scale.map(f32::to_bits));
    words[33..36].copy_from_slice(&frame.rgb_offset_x.map(f32::to_bits));
    words[36..39].copy_from_slice(&frame.rgb_offset_y.map(f32::to_bits));
    words[39..43].copy_from_slice(&frame.blur.map(f32::to_bits));
    words[43..45].copy_from_slice(&frame.seam_blur.map(f32::to_bits));
    words[45..47].copy_from_slice(&frame.seam_width.map(f32::to_bits));
    words[47] = frame.exposure.to_bits();
    for (slot, &transform) in words[48..]
        .as_chunks_mut::<7>()
        .0
        .iter_mut()
        .zip(plan.transforms())
    {
        *slot = transform_words(transform);
    }
    Ok(words)
}

fn image_size(layout: Layout, len: usize) -> Result<(usize, usize)> {
    if layout.buffer_len().is_none_or(|size| size > len) {
        return Err("画像のサイズと行幅が一致しません".into());
    }
    checked_size(layout.rect, layout.format.bytes_per_pixel())
}

fn checked_size(rect: Rect, pixel: usize) -> Result<(usize, usize)> {
    let (width, height) = (rect.width(), rect.height());
    if width <= 0 || height <= 0 {
        return Err("描画する矩形が空です".into());
    }
    let pitch = width as usize * pixel;
    Ok((
        pitch,
        pitch
            .checked_mul(height as usize)
            .ok_or("画像が大きすぎます")?,
    ))
}

fn scoped<T>(device: &Device, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let oom = device.push_error_scope(ErrorFilter::OutOfMemory);
    let internal = device.push_error_scope(ErrorFilter::Internal);
    let validation = device.push_error_scope(ErrorFilter::Validation);
    let result = work();
    let errors = [
        block(validation.pop()),
        block(internal.pop()),
        block(oom.pop()),
    ];
    if let Some(error) = errors.into_iter().flatten().next() {
        return Err(error_text(error));
    }
    result
}

use pollster::block_on as block;

fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
