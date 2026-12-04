use crate::{Frame, FrameArgs, Result, render_cpu};
use clap::{Args, ValueEnum, value_parser};
use kinejolt_core::{RenderPlan, cpu::Format};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Args)]
pub struct Options {
    #[arg(long, default_value = "cpu", value_enum)]
    backend: Backend,
    #[arg(long, default_value = "bgra8", value_enum)]
    format: BenchFormat,
    #[arg(long, default_value_t = 1, value_parser = value_parser!(u32).range(1..))]
    frames: u32,
    #[arg(long, default_value_t = 3)]
    warmup: u32,
    #[arg(long, default_value_t = 20, value_parser = value_parser!(u32).range(1..))]
    repeat: u32,
    #[arg(long)]
    report: Option<PathBuf>,
    /// wgpu の投入・待機・出力コピーと、対応 GPU の描画時間を記録する
    #[arg(long)]
    wgpu_timings: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Backend {
    Cpu,
    Cuda,
    Both,
    Wgpu,
    CpuWgpu,
    All,
}

#[derive(Clone, Copy, ValueEnum)]
enum BenchFormat {
    Bgra8,
    Bgra32f,
}

pub fn run(frame: &FrameArgs, options: Options) -> Result<()> {
    let last = frame
        .frame
        .checked_add(options.frames - 1)
        .ok_or("フレーム番号の範囲が大きすぎます")?;
    let format = match options.format {
        BenchFormat::Bgra8 => Format::Bgra8,
        BenchFormat::Bgra32f => Format::Bgra32,
    };
    let backend = options.backend;
    let cpu_requested = matches!(
        backend,
        Backend::Cpu | Backend::Both | Backend::CpuWgpu | Backend::All
    );
    let mut cuda = matches!(backend, Backend::Cuda | Backend::Both | Backend::All)
        .then(Cuda::new)
        .transpose()?;
    let wgpu_requested = matches!(backend, Backend::Wgpu | Backend::CpuWgpu | Backend::All);
    if options.wgpu_timings && !wgpu_requested {
        return Err("--wgpu-timings には wgpu を含むバックエンドが必要です".into());
    }
    let wgpu = wgpu_requested.then(|| Wgpu::new(options.wgpu_timings));
    let started = Instant::now();
    let source = frame.input(format)?;
    let input_us = elapsed_us(started);
    let mut cpu_output = cpu_requested.then(|| source.empty_like()).transpose()?;
    let mut cuda_output = cuda.as_ref().map(|_| source.empty_like()).transpose()?;
    let mut wgpu_output = wgpu.as_ref().map(|_| source.empty_like()).transpose()?;
    let values = frame.values();
    let mut frames = Vec::new();
    frames.try_reserve_exact(options.frames as usize)?;
    let mut failed = false;

    for index in frame.frame..=last {
        let started = Instant::now();
        let plan = frame.plan(index, source.rect(), &values);
        let prepare_us = elapsed_us(started);
        let mut cpu = None;
        let mut gpu = None;
        let mut wgpu_measurement = None;
        let cold = index == frame.frame;
        if let Some(output) = cpu_output.as_mut() {
            cpu = Some(measure(cold, &options, || {
                let started = Instant::now();
                render_cpu(&source, output, &plan)?;
                Ok(json!({ "total_us": elapsed_us(started) }))
            })?);
        }
        if let (Some(cuda), Some(output)) = (&mut cuda, &mut cuda_output) {
            gpu = Some(measure(cold, &options, || {
                cuda.render(&source, output, &plan)
            })?);
        }

        if let (Some(wgpu), Some(output)) = (&wgpu, &mut wgpu_output) {
            wgpu_measurement = Some(measure(cold, &options, || {
                wgpu.measure(&source, output, &plan, options.wgpu_timings)
            })?);
        }

        let mut comparison = None;
        let mut wgpu_comparison = None;
        if let Some(cpu) = cpu_output.as_mut()
            && (cuda.is_some() || wgpu.is_some())
        {
            // 計測後に、同じ入力で照合用の出力を作る。
            render_cpu(&source, cpu, &plan)?;
            if let (Some(cuda), Some(output)) = (&mut cuda, &mut cuda_output) {
                cuda.render(&source, output, &plan)?;
                let diff = compare(cpu, output, plan.identity());
                failed |= diff["out_of_tolerance_pixels"] != 0;
                comparison = Some(diff);
            }
            if let (Some(wgpu), Some(output)) = (&wgpu, &mut wgpu_output) {
                wgpu.render(&source, output, &plan)?;
                let diff = compare(cpu, output, plan.identity());
                failed |= diff["out_of_tolerance_pixels"] != 0;
                wgpu_comparison = Some(diff);
            }
        }

        frames.push(json!({
            "frame": index, "prepare_us": prepare_us,
            "identity": plan.identity(), "active_transforms": plan.transforms().len(),
            "cpu": cpu, "cuda": gpu, "comparison": comparison,
            "wgpu": wgpu_measurement, "wgpu_comparison": wgpu_comparison,
        }));
    }
    let parameter_values: std::collections::BTreeMap<_, _> = values
        .iter()
        .map(|(id, value)| (format!("{id:?}"), value))
        .collect();
    let rect = source.rect();
    // 同じデコード済み入力バッファかを判別する 64 ビット FNV-1a。
    let hash = source
        .bytes
        .iter()
        .fold(0xcbf29ce484222325_u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    let report = json!({
        "version": env!("CARGO_PKG_VERSION"), "revision": option_env!("KINEJOLT_REVISION"),
        "profile": env!("KINEJOLT_PROFILE"), "cuda_enabled": cfg!(all(windows, feature = "cuda")),
        "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "cpu": cpu_name(),
        "cuda_device": cuda.as_ref().and_then(Cuda::device), "wgpu_device": wgpu.as_ref().and_then(Wgpu::device),
        "input": frame.input, "pattern": frame.pattern.map(|value| value.to_possible_value().unwrap().get_name().to_owned()),
        "input_fnv1a64": format!("{hash:016x}"), "input_us": input_us,
        "width": rect.width(), "height": rect.height(), "format": options.format.to_possible_value().unwrap().get_name(),
        "fps": frame.fps, "parameters": parameter_values,
        "warmup": options.warmup, "repeat": options.repeat, "frames": frames,
    });
    if let Some(path) = options.report {
        let mut writer = BufWriter::new(File::create(path)?);
        serde_json::to_writer_pretty(&mut writer, &report)?;
        writeln!(writer)?;
        writer.flush()?;
    }
    for entry in frames {
        print!("フレーム {}", entry["frame"]);
        for backend in ["cpu", "cuda", "wgpu"] {
            if !entry[backend].is_null() {
                print!(
                    "  {} {:.1} µs (p95 {:.1} µs)",
                    backend.to_uppercase(),
                    entry[backend]["median_us"].as_f64().unwrap(),
                    entry[backend]["p95_us"].as_f64().unwrap()
                );
            }
        }
        if let Some(cpu) = entry["cpu"]["median_us"].as_f64() {
            for (backend, comparison_key) in [("cuda", "comparison"), ("wgpu", "wgpu_comparison")] {
                if let Some(gpu) = entry[backend]["median_us"].as_f64()
                    && gpu > 0.0
                {
                    print!(
                        "  CPU/{} {:.2} 倍  許容差超過 {} 画素",
                        backend.to_uppercase(),
                        cpu / gpu,
                        entry[comparison_key]["out_of_tolerance_pixels"]
                    );
                }
            }
        }
        println!();
    }
    if failed {
        return Err("CPU 参照との画素差が許容範囲を超えました".into());
    }
    Ok(())
}

fn measure(
    cold: bool,
    options: &Options,
    mut render: impl FnMut() -> Result<Value>,
) -> Result<Value> {
    let first = cold.then(&mut render).transpose()?;
    for _ in 0..options.warmup {
        render()?;
    }
    let samples = (0..options.repeat)
        .map(|_| render())
        .collect::<Result<Vec<_>>>()?;
    let mut sorted = samples
        .iter()
        .map(|sample| sample["total_us"].as_f64().unwrap())
        .collect::<Vec<_>>();
    sorted.sort_unstable_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    let median = if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    } else {
        sorted[middle]
    };
    let p95 = sorted[(sorted.len() * 95).div_ceil(100) - 1];
    Ok(
        json!({ "first": first, "samples": samples, "median_us": median, "p95_us": p95, "count": sorted.len() }),
    )
}

fn compare(cpu: &Frame, cuda: &Frame, exact: bool) -> Value {
    let format = cpu.layout.format;
    let float = format == Format::Bgra32;
    let (absolute, relative) = if exact {
        (0.0, 0.0)
    } else if float {
        (0.0001, 0.0001)
    } else {
        (1.0, 0.0)
    };
    let mut max_rgba = [0.0f64; 4];
    let mut different = 0;
    let mut outside = 0;
    let mut non_finite = 0;
    let size = format.bytes_per_pixel();
    for (a, b) in cpu
        .bytes
        .chunks_exact(size)
        .zip(cuda.bytes.chunks_exact(size))
    {
        let mut differs = false;
        let mut exceeds = false;
        let mut invalid = false;
        for (channel, index) in format.indices().into_iter().enumerate() {
            let value = |bytes: &[u8]| {
                if float {
                    f64::from(f32::from_ne_bytes(
                        bytes[index * 4..index * 4 + 4].try_into().unwrap(),
                    ))
                } else {
                    f64::from(bytes[index])
                }
            };
            let (a, b) = (value(a), value(b));
            if !a.is_finite() || !b.is_finite() {
                invalid = true;
                continue;
            }
            let delta = (a - b).abs();
            differs |= delta != 0.0;
            exceeds |= delta > absolute + relative * a.abs().max(b.abs());
            max_rgba[channel] = max_rgba[channel].max(delta);
        }
        different += usize::from(differs || invalid);
        outside += usize::from(exceeds || invalid);
        non_finite += usize::from(invalid);
    }
    json!({
        "max_abs_diff_rgba": max_rgba, "different_pixels": different,
        "out_of_tolerance_pixels": outside, "non_finite_pixels": non_finite,
        "absolute_tolerance": absolute, "relative_tolerance": relative,
        "unit": if float { "float" } else { "code_value" },
    })
}

fn elapsed_us(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000_000.0
}

fn cpu_name() -> Option<String> {
    if cfg!(target_os = "macos") {
        let output = std::process::Command::new("sysctl")
            .args(["-n", "machdep.cpu.brand_string"])
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().into())
    } else if cfg!(windows) {
        let name = std::env::var_os("SystemRoot").and_then(|root| {
            let program = std::path::PathBuf::from(root).join("System32/reg.exe");
            let output = std::process::Command::new(program)
                .args([
                    "query",
                    r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                    "/v",
                    "ProcessorNameString",
                ])
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .find_map(|line| {
                    let (_, name) = line
                        .trim_start()
                        .strip_prefix("ProcessorNameString")?
                        .split_once("REG_SZ")?;
                    Some(name.trim().to_owned())
                })
        });
        name.or_else(|| std::env::var("PROCESSOR_IDENTIFIER").ok())
    } else {
        None
    }
}

pub struct Cuda {
    #[cfg(all(windows, feature = "cuda"))]
    renderer: kinejolt_cuda::software::Renderer,
}

impl Cuda {
    pub fn new() -> Result<Self> {
        #[cfg(all(windows, feature = "cuda"))]
        {
            Ok(Self {
                renderer: Default::default(),
            })
        }
        #[cfg(not(all(windows, feature = "cuda")))]
        Err("CUDA は Windows の cuda 機能付きビルドで利用できます".into())
    }

    pub fn render(
        &mut self,
        source: &Frame,
        target: &mut Frame,
        plan: &RenderPlan,
    ) -> Result<Value> {
        #[cfg(all(windows, feature = "cuda"))]
        {
            use kinejolt_cuda::{
                Format,
                software::{HostLayout, Timings},
            };
            let layout = |frame: &Frame| HostLayout {
                rect: frame.rect(),
                stride: frame.layout.stride,
                upside_down: frame.layout.upside_down,
                format: match frame.layout.format {
                    kinejolt_core::cpu::Format::Bgra32 => Format::PrBgraF32,
                    _ => Format::PrBgra8,
                },
            };
            let mut timings = Timings::default();
            let started = Instant::now();
            self.renderer
                .lock()
                .and_then(|mut renderer| {
                    renderer.render(
                        layout(source),
                        &source.bytes,
                        layout(target),
                        &mut target.bytes,
                        plan,
                        Some(&mut timings),
                    )
                })
                .map_err(|error| format!("CUDA: {error}"))?;
            Ok(json!({
                "total_us": elapsed_us(started), "upload_us": timings.upload_us,
                "kernel_us": timings.kernel_us, "download_us": timings.download_us,
            }))
        }
        #[cfg(not(all(windows, feature = "cuda")))]
        {
            let _ = (source, target, plan);
            Err("CUDA は Windows の cuda 機能付きビルドで利用できます".into())
        }
    }

    fn device(&self) -> Option<Value> {
        #[cfg(all(windows, feature = "cuda"))]
        {
            let renderer = self.renderer.lock().ok()?;
            let (name, version) = renderer.device_info().ok()?;
            Some(json!({
                "driver_version": nvidia_driver_version(),
                "name": name,
                "driver_api_version": version,
            }))
        }
        #[cfg(not(all(windows, feature = "cuda")))]
        None
    }
}

#[cfg(all(windows, feature = "cuda"))]
fn nvidia_driver_version() -> Option<String> {
    let program =
        std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/nvidia-smi.exe");
    let output = std::process::Command::new(program)
        .args(["--query-gpu=driver_version", "--format=csv,noheader"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

#[derive(Default)]
pub struct Wgpu {
    #[cfg(any(windows, target_os = "macos"))]
    renderer: kinejolt_wgpu::Renderer,
}

impl Wgpu {
    fn new(timings: bool) -> Self {
        if timings {
            #[cfg(any(windows, target_os = "macos"))]
            return Self {
                renderer: kinejolt_wgpu::Renderer::with_gpu_timestamps(),
            };
        }
        Self::default()
    }

    fn measure(
        &self,
        source: &Frame,
        target: &mut Frame,
        plan: &RenderPlan,
        timings: bool,
    ) -> Result<Value> {
        #[cfg(any(windows, target_os = "macos"))]
        if timings {
            let started = Instant::now();
            let timings = self
                .renderer
                .render_timed(
                    source.layout,
                    &source.bytes,
                    target.layout,
                    &mut target.bytes,
                    plan,
                )
                .map_err(|error| format!("wgpu: {error}"))?;
            return Ok(json!({
                "total_us": elapsed_us(started), "submit_us": timings.submit_us,
                "wait_us": timings.wait_us, "copy_out_us": timings.copy_out_us,
                "gpu_draw_us": timings.gpu_draw_us,
            }));
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = timings;
        self.render(source, target, plan)
    }

    pub fn render(&self, source: &Frame, target: &mut Frame, plan: &RenderPlan) -> Result<Value> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let started = Instant::now();
            self.renderer
                .render(
                    source.layout,
                    &source.bytes,
                    target.layout,
                    &mut target.bytes,
                    plan,
                )
                .map_err(|error| format!("wgpu: {error}"))?;
            Ok(json!({"total_us": elapsed_us(started)}))
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = (source, target, plan);
            Err("wgpu 描画は Windows と macOS で利用できます".into())
        }
    }

    fn device(&self) -> Option<Value> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let adapter = self.renderer.adapter()?;
            Some(json!({ "name": adapter.name, "driver": adapter.driver,
                "driver_info": adapter.driver_info, "backend": format!("{:?}", adapter.backend) }))
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        None
    }
}

#[cfg(all(test, windows, feature = "cuda"))]
mod tests {
    use super::*;
    use kinejolt_core::{Mode, Settings};

    #[test]
    #[ignore = "対応する Windows NVIDIA デバイスが必要"]
    fn real_cuda_and_cpu_match_known_identity_and_exposure_pixels() -> Result<()> {
        let mut cuda = Cuda::new()?;
        let mut settings = Settings::default();
        settings.motion.mode = Mode::Static;
        settings.exposure.value.ev = 1.0;

        for (format, input, exposed) in [
            (
                Format::Bgra8,
                vec![10, 20, 30, 128, 7, 8, 9, 0],
                vec![20, 40, 60, 128, 0, 0, 0, 0],
            ),
            (
                Format::Bgra32,
                [-0.25f32, 0.25, 1.5, 0.5, 0.125, -0.5, 2.0, 0.0]
                    .into_iter()
                    .flat_map(f32::to_ne_bytes)
                    .collect(),
                [-0.5f32, 0.5, 3.0, 0.5, 0.0, 0.0, 0.0, 0.0]
                    .into_iter()
                    .flat_map(f32::to_ne_bytes)
                    .collect(),
            ),
        ] {
            let mut source = Frame::chart(2, 1, format)?;
            source.bytes.copy_from_slice(&input);
            let mut target = source.empty_like()?;
            for (amount, expected) in [(0.0, input), (1.0, exposed)] {
                settings.motion.amount = amount;
                let plan =
                    settings.prepare_frame(0.0, source.rect(), [2.0, 1.0], [1.0; 2], None, &[]);
                target.bytes.fill(0xff);
                render_cpu(&source, &mut target, &plan)?;
                assert_eq!(target.bytes, expected, "CPU {format:?}, amount={amount}");
                target.bytes.fill(0xff);
                cuda.render(&source, &mut target, &plan)?;
                assert_eq!(target.bytes, expected, "CUDA {format:?}, amount={amount}");
            }
        }
        Ok(())
    }
}
