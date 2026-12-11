mod bench;
mod image;

use clap::{Args, Parser, Subcommand, ValueEnum};
use image::Frame;
use kinejolt_core::cpu::{self, Format};
use kinejolt_core::parameters::{self, Id, Kind, SPECS};
use kinejolt_core::{Rect, RenderPlan};
use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::process::ExitCode;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(
    version,
    about = "Adobe アプリを起動せずに Kinejolt のフレームを描画する"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 指定フレームを PNG に保存する
    Render {
        #[command(flatten)]
        frame: FrameArgs,
        #[arg(long, value_enum, default_value = "cpu")]
        backend: RenderBackend,
        #[arg(long)]
        output: PathBuf,
    },
    /// フレーム描画を計測し、両経路を指定した場合は画素を照合する
    Bench {
        #[command(flatten)]
        frame: FrameArgs,
        #[command(flatten)]
        bench: bench::Options,
    },
}

#[derive(Args)]
struct FrameArgs {
    /// 入力 PNG
    #[arg(long, conflicts_with = "pattern", required_unless_present = "pattern")]
    input: Option<PathBuf>,
    /// 内蔵のテスト画像
    #[arg(long, value_enum, requires = "size")]
    pattern: Option<Pattern>,
    /// テスト画像の幅と高さ (1920x1080)
    #[arg(long, requires = "pattern", value_parser = image::size)]
    size: Option<(u32, u32)>,
    #[arg(long, value_enum)]
    preset: Option<Preset>,
    /// Adobe と同じ単位でパラメーターを指定する (BlurSize=24)
    #[arg(long = "set", value_parser = parameter, value_name = "ID=VALUE")]
    overrides: Vec<(Id, f64)>,
    /// FPS を整数または分数で指定する (24000/1001)
    #[arg(long, default_value = "24", value_parser = frame_rate)]
    fps: (u32, u32),
    /// 0 始まりのフレーム番号
    #[arg(long, default_value_t = 0)]
    frame: u32,
}

#[derive(Clone, Copy, ValueEnum)]
enum Pattern {
    Chart,
}

#[derive(Clone, Copy, ValueEnum)]
enum RenderBackend {
    Cpu,
    Cuda,
    Wgpu,
}

#[derive(Clone, Copy, ValueEnum)]
enum Preset {
    Handheld,
    Punch,
    BassHit,
    RgbGlitch,
    FilmJitter,
    Earthquake,
    ChromaticLens,
    Strobe,
}

impl Preset {
    fn choice(self) -> i32 {
        match self {
            Self::Handheld => 2,
            Self::Punch => 3,
            Self::BassHit => 4,
            Self::RgbGlitch => 5,
            Self::FilmJitter => 6,
            Self::Earthquake => 7,
            Self::ChromaticLens => 8,
            Self::Strobe => 9,
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("エラー: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Render {
            frame,
            backend,
            output,
        } => {
            let source = frame.input(Format::Bgra8)?;
            let mut result = source.empty_like()?;
            let plan = frame.plan(frame.frame, source.rect(), &frame.values());
            match backend {
                RenderBackend::Cpu => render_cpu(&source, &mut result, &plan)?,
                RenderBackend::Cuda => {
                    bench::Cuda::new()?.render(&source, &mut result, &plan)?;
                }
                RenderBackend::Wgpu => {
                    bench::Wgpu::default().render(&source, &mut result, &plan)?;
                }
            }
            result.write_png(&output)
        }
        Command::Bench { frame, bench } => bench::run(&frame, bench),
    }
}

impl FrameArgs {
    fn input(&self, format: Format) -> Result<Frame> {
        match &self.input {
            Some(path) => Frame::read_png(path, format),
            None => {
                let (width, height) = self.size.expect("pattern に size が必要");
                Frame::chart(width, height, format)
            }
        }
    }

    fn values(&self) -> HashMap<Id, f64> {
        let preset = self
            .preset
            .and_then(|preset| parameters::preset_values(preset.choice()));
        let mut values: HashMap<_, _> = SPECS
            .iter()
            .filter(|spec| value_parameter(spec.id))
            .map(|&spec| {
                let value = match preset {
                    Some(values) if spec.id != Id::Amount => parameters::preset_value(values, spec),
                    _ => spec.initial_value(),
                };
                (spec.id, value)
            })
            .collect();
        values.extend(self.overrides.iter().copied());
        values
    }

    fn plan(&self, index: u32, rect: Rect, values: &HashMap<Id, f64>) -> RenderPlan {
        let get = |id| Ok::<_, Infallible>(values[&id]);
        let (numerator, denominator) = self.fps;
        let seconds = f64::from(index) * f64::from(denominator) / f64::from(numerator);
        let frame_step = f64::from(denominator) / f64::from(numerator);
        let settings = parameters::read(get).unwrap();
        let shutter = parameters::shutter_samples(&settings, frame_step, get, |offset| {
            parameters::read_transform_sample(seconds + offset, get)
        })
        .unwrap();
        settings.prepare_frame(
            seconds,
            rect,
            rect.unscaled_size([1.0; 2]),
            [1.0; 2],
            None,
            &shutter,
        )
    }
}

fn render_cpu(source: &Frame, target: &mut Frame, plan: &RenderPlan) -> Result<()> {
    cpu::render(
        source.layout,
        &source.bytes,
        target.layout,
        &mut target.bytes,
        plan,
        || Ok::<_, Infallible>(()),
    )
    .map_err(|error| format!("CPU 描画: {error:?}").into())
}

fn value_parameter(id: Id) -> bool {
    !matches!(id, Id::Preset | Id::TimeOrigin)
        && matches!(
            id.spec().kind,
            Kind::Menu(..) | Kind::Number(..) | Kind::Integer(..) | Kind::Percent(..)
        )
}

fn parameter(argument: &str) -> std::result::Result<(Id, f64), String> {
    let (name, value) = argument
        .split_once('=')
        .ok_or("ID=VALUE の形式で指定してください")?;
    let id = SPECS
        .iter()
        .map(|spec| spec.id)
        .find(|&id| {
            value_parameter(id)
                && (format!("{id:?}") == name || name.parse::<i32>() == Ok(id as i32))
        })
        .ok_or_else(|| format!("不明なパラメーター {name}"))?;
    let value: f64 = value
        .parse()
        .map_err(|_| format!("{name} は数値で指定してください"))?;
    let (min, max) = id.spec().valid_range();
    if !(min..=max).contains(&value) {
        return Err(format!("{name} の範囲は {min}〜{max} です"));
    }
    if matches!(id.spec().kind, Kind::Menu(..) | Kind::Integer(..)) && value.fract() != 0.0 {
        return Err(format!("{name} は整数で指定してください"));
    }
    Ok((id, value))
}

fn frame_rate(argument: &str) -> std::result::Result<(u32, u32), String> {
    let (numerator, denominator) = argument.split_once('/').unwrap_or((argument, "1"));
    let parse = |part: &str| {
        part.parse::<std::num::NonZeroU32>()
            .map(std::num::NonZeroU32::get)
    };
    match (parse(numerator), parse(denominator)) {
        (Ok(n), Ok(d)) => Ok((n, d)),
        _ => Err("FPS は正の整数または分数で指定してください".into()),
    }
}
