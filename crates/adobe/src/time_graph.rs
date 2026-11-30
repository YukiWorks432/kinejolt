use crate::{ae, controls, cpu, locale};
use ae::drawbot::{ColorRgba, PointF32, RectF32, TextAlignment, TextTruncation};
use controls::Id;
use kinejolt_core::Settings;
struct Plot {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Plot {
    fn new(frame: ae::Rect) -> Option<Self> {
        (frame.width() >= 110 && frame.height() >= 94).then_some(Self {
            left: frame.left as f32 + 42.0,
            top: frame.top as f32 + 47.0,
            right: frame.right as f32 - 11.0,
            bottom: frame.bottom as f32 - 23.0,
        })
    }

    fn x(&self, t: f32) -> f32 {
        self.left + t * (self.right - self.left)
    }

    fn y(&self, value: f32, shape: bool) -> f32 {
        let fraction = if shape { value } else { (value + 1.0) * 0.5 };
        self.bottom - fraction * (self.bottom - self.top)
    }

    fn duration(&self, x: f32) -> f64 {
        (f64::from((x - self.left) / (self.right - self.left)) * 100.0).round()
    }
}

pub(crate) fn refresh(params: &ae::Parameters<Id>, input: ae::InData) {
    if let Ok(graph) = params.get(Id::TimeGraph)
        && graph.ui_flags().contains(ae::ParamUIFlags::CONTROL)
    {
        let mut definition = *graph.as_ref();
        let update = ae::ParamDef::from_raw(input, &mut definition, graph.index());
        let _ = update.update_param_ui();
    }
}

pub(crate) fn event(
    input: ae::InData,
    params: &mut ae::Parameters<Id>,
    event: &mut ae::EventExtra,
) -> Result<(), ae::Error> {
    let context = event.as_ref().contextH;
    if context.is_null() {
        return Ok(());
    }
    let context = unsafe { *context };
    if context.is_null() || event.window_type() != ae::WindowType::Effect {
        return Ok(());
    }

    // ホストが各エフェクトの UI コンテキスト専用に確保する領域。
    // モードとドラッグ中の整数パーセントを保持する。0 はドラッグなし。
    let state = unsafe { std::ptr::addr_of_mut!((*context).plugin_state) };
    let [timing, pending, ..] = unsafe { *state };
    let kind = event.as_ref().e_type;
    match kind {
        ae::sys::PF_Event_NEW_CONTEXT => {
            unsafe { *state = [0; 4] };
            return Ok(());
        }
        ae::sys::PF_Event_DEACTIVATE => {
            unsafe { (*state)[1] = 0 };
            return Ok(());
        }
        ae::sys::PF_Event_DRAW | ae::sys::PF_Event_DO_CLICK | ae::sys::PF_Event_DRAG
            if params.index(Id::TimeGraph) == Some(event.param_index())
                && event.effect_area() == ae::EffectArea::Control => {}
        _ => return Ok(()),
    }

    let frame = event.current_frame();
    let Some(plot) = Plot::new(frame) else {
        return Ok(());
    };
    let settings = controls::read(|id| controls::ae_value(params, id))?;
    let has_shape = settings.motion.event_envelope(0.0).is_some();
    let shape = has_shape && timing == 0;
    let duration = if pending == 0 {
        controls::ae_value(params, Id::Duration)?
    } else {
        pending as f64
    };
    let mut flags = ae::EventOutFlags::HANDLED_EVENT | ae::EventOutFlags::UPDATE_NOW;
    match event.event() {
        ae::Event::Draw(_) => {
            if !event.in_flags().contains(ae::EventInFlags::DONT_DRAW) {
                draw(event, &plot, settings, shape, has_shape, duration, input)?;
                event.set_event_out_flags(ae::EventOutFlags::HANDLED_EVENT);
            }
            return Ok(());
        }
        ae::Event::Click(click) => {
            let point = click.screen_point();
            let x = point.h as f32;
            let y = point.v as f32;
            if has_shape
                && x >= frame.left as f32
                && x <= frame.right as f32
                && y >= frame.top as f32
                && y <= frame.top as f32 + 22.0
            {
                unsafe { (*state)[0] = 1 - timing };
            } else if shape
                && (x - plot.x(duration as f32 / 100.0)).abs() <= 10.0
                && (y - plot.bottom).abs() <= 10.0
            {
                unsafe { (*state)[1] = duration.round() as _ };
                event.set_send_drag(true);
                flags |= ae::EventOutFlags::NEVER_UPDATE;
            } else {
                return Ok(());
            }
        }
        ae::Event::Drag(drag) if pending != 0 => {
            let last = event.last_time();
            let duration = controls::duration_percent(plot.duration(drag.screen_point().h as f32));
            unsafe { (*state)[1] = if shape && !last { duration as _ } else { 0 } };
            if shape && last {
                controls::write_duration(params, duration)?;
            } else {
                flags |= ae::EventOutFlags::NEVER_UPDATE;
            }
        }
        _ => return Ok(()),
    }
    if !input.pica_basic_suite_ptr().is_null()
        && let Ok(app) = ae::pf::suites::App::new()
    {
        let _ = app.invalidate_rect(event.context_handle(), Some(frame));
    }
    event.set_event_out_flags(flags);
    Ok(())
}

fn draw(
    event: &ae::EventExtra,
    plot: &Plot,
    mut settings: Settings,
    shape: bool,
    has_shape: bool,
    duration: f64,
    input: ae::InData,
) -> Result<(), ae::Error> {
    const BG: ColorRgba = ColorRgba {
        red: 0.11,
        green: 0.13,
        blue: 0.16,
        alpha: 1.0,
    };
    const GRID: ColorRgba = ColorRgba {
        red: 0.33,
        green: 0.37,
        blue: 0.42,
        alpha: 1.0,
    };
    const TEXT: ColorRgba = ColorRgba {
        red: 0.91,
        green: 0.93,
        blue: 0.96,
        alpha: 1.0,
    };
    const SLIDE: ColorRgba = ColorRgba {
        red: 0.31,
        green: 0.83,
        blue: 0.95,
        alpha: 1.0,
    };
    const SCALE: ColorRgba = ColorRgba {
        red: 1.0,
        green: 0.68,
        blue: 0.44,
        alpha: 1.0,
    };

    let frame = event.current_frame();
    let bot = event.context_handle().drawing_reference()?;
    let supplier = bot.supplier()?;
    let surface = bot.surface()?;
    surface.paint_rect(
        &BG,
        &RectF32 {
            left: frame.left as f32,
            top: frame.top as f32,
            width: frame.width() as f32,
            height: frame.height() as f32,
        },
    )?;
    let mut axes = supplier.new_path()?;
    let marks = if shape {
        [0.0, 0.5, 1.0]
    } else {
        [-1.0, 0.0, 1.0]
    };
    for value in marks {
        let y = plot.y(value, shape);
        axes.move_to(plot.left, y)?;
        axes.line_to(plot.right, y)?;
    }
    axes.move_to(plot.left, plot.top)?;
    axes.line_to(plot.left, plot.bottom)?;
    surface.stroke_path(&supplier.new_pen(&GRID, 1.0)?, &axes)?;

    settings.motion.duration = duration as f32 / 100.0;
    let now = cpu::seconds(input);
    let time = if shape {
        1.0 / f64::from(settings.motion.frequency)
    } else {
        2.0
    };
    let samples = 512;
    let mut slide = supplier.new_path()?;
    let mut scale = supplier.new_path()?;
    for step in 0..=samples {
        let fraction = step as f32 / samples as f32;
        let [a, b] = if shape {
            [
                settings
                    .motion
                    .event_envelope(fraction / settings.motion.duration)
                    .unwrap_or(0.0),
                0.0,
            ]
        } else {
            settings.time_signals(now + f64::from(fraction) * time)
        };
        let x = plot.x(fraction);
        if step == 0 {
            slide.move_to(x, plot.y(a, shape))?;
        } else {
            slide.line_to(x, plot.y(a, shape))?;
        }
        if !shape {
            if step % 8 == 0 {
                scale.move_to(x, plot.y(b, shape))?;
            } else if step % 8 < 6 {
                scale.line_to(x, plot.y(b, shape))?;
            }
        }
    }
    surface.stroke_path(&supplier.new_pen(&SLIDE, 1.75)?, &slide)?;
    if shape {
        let x = plot.x(settings.motion.duration);
        let mut handle = supplier.new_path()?;
        handle.move_to(x, plot.top)?;
        handle.line_to(x, plot.bottom)?;
        surface.stroke_path(&supplier.new_pen(&SLIDE, 1.0)?, &handle)?;
        surface.paint_rect(
            &SLIDE,
            &RectF32 {
                left: x - 3.0,
                top: plot.bottom - 3.0,
                width: 6.0,
                height: 6.0,
            },
        )?;
    } else {
        surface.stroke_path(&supplier.new_pen(&SCALE, 1.5)?, &scale)?;
    }

    if !supplier.supports_text()? {
        return Ok(());
    }
    let font = supplier.new_default_font(supplier.default_font_size()?)?;
    let text = supplier.new_brush(&TEXT)?;
    let slide_text = supplier.new_brush(&SLIDE)?;
    let scale_text = supplier.new_brush(&SCALE)?;
    let left = frame.left as f32 + 6.0;
    let top = frame.top as f32;
    let label = |label: &str, x: f32, y: f32, brush| {
        surface.draw_string(
            brush,
            &font,
            label,
            &PointF32 { x, y },
            TextAlignment::Left,
            TextTruncation::EndEllipsis,
            (plot.right - x).max(1.0),
        )
    };
    let japanese = locale::japanese(input);
    let local = |ja: &'static str, en: &'static str| if japanese { ja } else { en };
    let title = if shape {
        local("1回の形  >  発生タイミング", "Event Shape  >  Timing")
    } else if has_shape {
        local("発生タイミング  >  1回の形", "Timing  >  Event Shape")
    } else {
        local("時間推移", "Timing")
    };
    label(title, left, top + 16.0, &text)?;
    if shape {
        let cycle = time * 1000.0;
        let active = cycle * duration / 100.0;
        let summary = if japanese {
            format!("周期 {cycle:.0} ms / 持続 {active:.0} ms")
        } else {
            format!("Period {cycle:.0} ms / Duration {active:.0} ms")
        };
        label(&summary, left, top + 35.0, &text)?;
    } else {
        label(
            local("水平スライド", "Slide X"),
            left,
            top + 35.0,
            &slide_text,
        )?;
        label(local("拡縮", "Scale"), left + 93.0, top + 35.0, &scale_text)?;
    }
    for value in marks {
        label(
            &format!("{:.0}%", value * 100.0),
            left,
            plot.y(value, shape) + 4.0,
            &text,
        )?;
    }
    label("0", plot.left, plot.bottom + 17.0, &text)?;
    let end = if shape {
        format!("{:.0} ms", time * 1000.0)
    } else {
        "+2 s".into()
    };
    label(
        &end,
        (plot.right - 52.0).max(plot.left + 10.0),
        plot.bottom + 17.0,
        &text,
    )?;
    Ok(())
}
