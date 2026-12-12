use crate::{ae, controls, locale};
use ae::drawbot::{ColorRgba, PointF32, RectF32, TextAlignment, TextTruncation};
use controls::Id;
use kinejolt_core::{Mode, Motion, Settings};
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
    plugin_id: Option<ae::aegp::PluginId>,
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

    let [timing, pending, ..] = unsafe { *state };
    let frame = event.current_frame();
    let Some(plot) = Plot::new(frame) else {
        return Ok(());
    };
    let mut settings = controls::read(|id| controls::ae_value(params, id))?;
    let has_shape = settings.motion.event_envelope(0.0).is_some();
    let shape = has_shape && timing == 0;
    let duration = if !shape || pending == 0 {
        controls::ae_value(params, Id::Duration)?
    } else {
        pending as f64
    };
    let mut flags = ae::EventOutFlags::HANDLED_EVENT | ae::EventOutFlags::UPDATE_NOW;
    match event.event() {
        ae::Event::Draw(_) => {
            if !event.in_flags().contains(ae::EventInFlags::DONT_DRAW) {
                let motion = crate::MotionContext::read(input, params, plugin_id)?;
                settings.motion.seed =
                    motion.value(Id::Seed, f64::from(settings.motion.seed)) as i32;
                draw(
                    event,
                    &plot,
                    settings,
                    shape,
                    has_shape,
                    duration,
                    (motion.seconds, locale::japanese(input)),
                )?;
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

const TRACE_STEPS: u32 = 512;

fn shape_points(motion: Motion) -> impl Iterator<Item = (f32, f32)> {
    (0..=TRACE_STEPS)
        .map(move |step| {
            let fraction = step as f32 / TRACE_STEPS as f32;
            let amplitude = motion
                .event_envelope(fraction.min(1.0_f32.next_down()))
                .unwrap_or(0.0);
            (fraction * motion.duration, amplitude)
        })
        .chain([(motion.duration, 0.0), (1.0, 0.0)])
}

fn timing_samples(settings: Settings, start: f64) -> (f64, impl Iterator<Item = [f32; 2]>) {
    let motion = settings.motion;
    let independent_rate = settings.slide.rate.max(settings.scale.rate);
    let rate = match motion.sync {
        0.0 => independent_rate,
        1.0 => 1.0,
        _ => independent_rate.max(1.0),
    };
    let frequency = motion.frequency * f64::from(rate);
    let span = if motion.mode == Mode::Static {
        2.0
    } else {
        (6.0 / frequency).min(2.0)
    };
    let step_seconds = span / f64::from(TRACE_STEPS);
    // 最短のスパイクは周期の0.15%。表示の1区間に収まる短い動きも、ピークを残す。
    let inner_steps = if motion.event_envelope(0.0).is_some() {
        (step_seconds * frequency * 2048.0).ceil() as u32
    } else {
        1
    };
    let samples = (0..=TRACE_STEPS).map(move |step| {
        let origin = start + f64::from(step) * step_seconds;
        let mut peak = settings.time_signals(origin);
        if step != TRACE_STEPS {
            for index in 1..inner_steps {
                let offset = step_seconds * f64::from(index) / f64::from(inner_steps);
                for (value, sampled) in peak.iter_mut().zip(settings.time_signals(origin + offset))
                {
                    if sampled.abs() > value.abs() {
                        *value = sampled;
                    }
                }
            }
        }
        peak
    });
    (span, samples)
}

fn draw(
    event: &ae::EventExtra,
    plot: &Plot,
    mut settings: Settings,
    shape: bool,
    has_shape: bool,
    duration: f64,
    (now, japanese): (f64, bool),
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
    let mut slide = supplier.new_path()?;
    let mut scale = supplier.new_path()?;
    let time = if shape {
        slide.move_to(plot.left, plot.bottom)?;
        for (x, y) in shape_points(settings.motion) {
            slide.line_to(plot.x(x), plot.y(y, true))?;
        }
        1.0 / settings.motion.frequency
    } else {
        let (span, trace) = timing_samples(settings, now);
        if let Some(beat) = settings.motion.beat
            && settings.motion.mode != Mode::Static
        {
            let frequency = settings.motion.frequency;
            let phase = (now - beat.origin_seconds) * frequency;
            let last = phase + span * frequency;
            let first = phase.ceil() as i64;
            let last = last.floor() as i64;
            if first <= last {
                let mut guide = supplier.new_path()?;
                for tick in first..=last {
                    let x = plot.x(((tick as f64 - phase) / (span * frequency)) as f32);
                    guide.move_to(x, plot.top)?;
                    guide.line_to(x, plot.bottom)?;
                }
                surface.stroke_path(&supplier.new_pen(&GRID, 1.0)?, &guide)?;
            }
        }
        for (step, [a, b]) in trace.enumerate() {
            let x = plot.x(step as f32 / TRACE_STEPS as f32);
            if step == 0 {
                slide.move_to(x, plot.y(a, false))?;
                scale.move_to(x, plot.y(b, false))?;
            } else {
                slide.line_to(x, plot.y(a, false))?;
                scale.line_to(x, plot.y(b, false))?;
            }
        }
        span
    };
    if !shape {
        surface.stroke_path(&supplier.new_pen(&SCALE, 3.5)?, &scale)?;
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
    let end = if shape || time < 1.0 {
        format!("{:.0} ms", time * 1000.0)
    } else {
        format!("{time:.1} s")
    };
    label(
        &end,
        (plot.right - 52.0).max(plot.left + 10.0),
        plot.bottom + 17.0,
        &text,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_pulses_still_appear_in_the_graph() {
        let mut settings = Settings::default();
        settings.motion.mode = Mode::Spike;
        settings.motion.duration = 0.01;
        settings.motion.attack = 1.0;
        settings.motion.decay = 0.0;
        // スパイクが正となるのは、周期の最初の0.15%の内部だけ。
        let points = shape_points(settings.motion);
        let active: Vec<_> = points.filter(|(_, value)| *value > 0.0).collect();
        assert!(!active.is_empty());
        assert!(active.iter().all(|(x, _)| *x < 0.0015));

        settings.motion.mode = Mode::Hold;
        settings.motion.frequency = 16.0;
        settings.motion.randomness = 0.0;
        settings.motion.sync = 0.0;
        settings.motion.seed = 7;
        settings.slide.rate = 16.0;
        settings.scale.rate = 16.0;
        // 2秒を512等分する方法では、256 Hzの1周期につき常に同じ位相を外す。
        for (frequency, rate) in [(16.0, 16.0), (60.0, 0.01)] {
            settings.motion.frequency = frequency;
            settings.slide.rate = rate;
            settings.scale.rate = rate;
            let (span, points) = timing_samples(settings, 0.0);
            if rate == 0.01 {
                // 非同期で個別倍率が両方0.01なら、60 Hzではなく0.6 Hzを基準に表示する。
                assert_eq!(span, 2.0);
            }
            let present = points.fold([false; 2], |[slide, scale], values| {
                [slide || values[0] != 0.0, scale || values[1] != 0.0]
            });
            assert_eq!(present, [true; 2]);
        }
    }
}
