use crate::{ae, locale};
use Id::*;
use Show::{Always, Never};
use kinejolt_core::FOLLOW_SAMPLE_SECONDS;
use kinejolt_core::parameters::{
    BPM_UNIT, Kind, SPECS, Show, Spec, checked, preset_value, preset_values, shown,
};
pub(crate) use kinejolt_core::parameters::{
    Id, SampledFrame, read, read_slide_sample, read_transform_sample, shutter_samples,
};
#[cfg(test)]
use kinejolt_core::{Mode, Settings, SlideDistance};

pub(crate) fn register(
    params: &mut ae::Parameters<Id>,
    input: ae::InData,
    graph: bool,
) -> Result<(), ae::Error> {
    // 日本語を表現できない文字コードでは、項目と選択肢をまとめて英語へ戻す。
    let localized = locale::japanese_encoder(input).and_then(|encode| {
        SPECS
            .iter()
            .map(|spec| {
                let name = if spec.ja.is_empty() {
                    std::ffi::CString::default()
                } else {
                    encode(spec.ja)?
                };
                if name.to_bytes_with_nul().len() > 32 {
                    return None;
                }
                let options = match spec.kind {
                    Kind::Menu(_, ja) => Some(encode(&ja.join("|"))?),
                    Kind::Checkbox(_) => Some(encode("インデックスごとにシードをランダムにする")?),
                    _ => None,
                };
                Some((name, options))
            })
            .collect::<Option<Vec<_>>>()
    });
    for (index, spec) in SPECS.iter().enumerate() {
        let localized = localized.as_ref().map(|strings| &strings[index]);
        let (slider_min, slider_max, _) = spec.kind.limits();
        let (min, max) = spec.valid_range();
        let default = spec.initial_value();
        let mut flags = match spec.kind {
            Kind::Menu(..) | Kind::Checkbox(..) | Kind::Button => {
                ae::ParamFlag::SUPERVISE | ae::ParamFlag::CANNOT_TIME_VARY
            }
            Kind::GroupStart { collapsed: true } => ae::ParamFlag::START_COLLAPSED,
            _ => ae::ParamFlag::empty(),
        };
        if graph
            && matches!(
                spec.id,
                Frequency
                    | Tempo
                    | BeatOrigin
                    | Duration
                    | Probability
                    | Attack
                    | Decay
                    | Randomness
                    | Minimum
                    | Sync
                    | Octaves
                    | Seed
                    | TimeOrigin
                    | RandomizeByIndex
                    | SlideRate
                    | SlideSeed
                    | ZoomRate
                    | ZoomSeed
            )
        {
            flags |= ae::ParamFlag::SUPERVISE;
        }
        if !matches!(spec.show, Always | Never) {
            flags |= ae::ParamFlag::SKIP_REVEAL_WHEN_UNHIDDEN;
        }
        if matches!(spec.id, Octaves | ShutterSamples) {
            flags |= ae::ParamFlag::CANNOT_INTERP | ae::ParamFlag::USE_VALUE_FOR_OLD_PROJECTS;
        }
        if matches!(spec.id, Tempo | BeatOrigin) {
            flags |= ae::ParamFlag::CANNOT_TIME_VARY;
        }
        if matches!(
            spec.id,
            SpeedUnit
                | Tempo
                | BeatInterval
                | BeatOrigin
                | SharedEventStart
                | TimeOrigin
                | RandomizeByIndex
                | AutoZoom
        ) {
            flags |= ae::ParamFlag::USE_VALUE_FOR_OLD_PROJECTS;
        }
        let invisible = (input.is_premiere() && matches!(spec.id, TimeOrigin | RandomizeByIndex))
            || !shown(spec.show, |id| {
                Ok::<_, ae::Error>(id.spec().initial_value())
            })?;
        let add = |param: &mut ae::ParamDef| {
            if let Some((name, _)) = localized {
                let raw = &mut param.as_mut().name_do_not_use_directly;
                raw.fill(0);
                for (slot, byte) in raw.iter_mut().zip(name.to_bytes()) {
                    *slot = *byte as _;
                }
            }
            param.set_id(spec.id as i32);
            param.set_flags(flags);
            param.set_ui_flag(ae::ParamUIFlags::INVISIBLE, invisible);
            -1
        };
        match spec.kind {
            Kind::Graph => {
                params.add_customized(spec.id, spec.en, ae::NullDef::new(), |param| {
                    let index = add(param);
                    param.set_ui_flag(ae::ParamUIFlags::CONTROL, graph);
                    param.set_ui_flag(ae::ParamUIFlags::INVISIBLE, !graph);
                    param.set_ui_width(340);
                    param.set_ui_height(146);
                    index
                })?;
            }
            Kind::GroupStart { .. } | Kind::GroupEnd => {
                let group_type = if matches!(spec.kind, Kind::GroupStart { .. }) {
                    ae::ParamType::GroupStart
                } else {
                    ae::ParamType::GroupEnd
                };
                params.add_customized(spec.id, spec.en, ae::NullDef::new(), |param| {
                    param.as_mut().param_type = group_type.into();
                    add(param)
                })?;
                // SDK ラッパーはカスタマイズ前の型を記録するため、登録後の型に揃える。
                params
                    .map
                    .get_mut(&spec.id)
                    .ok_or(ae::Error::InvalidIndex)?
                    .type_ = group_type;
            }
            Kind::Button => {
                let def = ae::ButtonDef::setup(|button| {
                    button.set_label(spec.en);
                });
                params.add_customized(spec.id, spec.en, def, |param| {
                    if let Some((name, _)) = localized {
                        param.as_mut().u.button_d.u.namesptr = name.as_ptr();
                    }
                    add(param)
                })?;
            }
            Kind::Menu(en, _) => {
                let def = ae::PopupDef::setup(|popup| {
                    popup.set_options(en);
                    popup.set_default(default as i32);
                    popup.set_value(default as i32);
                });
                params.add_customized(spec.id, spec.en, def, |param| {
                    if let Some((_, Some(text))) = localized {
                        param.as_mut().u.pd.u.namesptr = text.as_ptr();
                    }
                    add(param)
                })?;
            }
            Kind::Checkbox(enabled) => {
                let def = ae::CheckBoxDef::setup(|checkbox| {
                    checkbox.set_default(enabled);
                    checkbox.set_value(enabled);
                });
                params.add_customized(spec.id, spec.en, def, |param| {
                    if let Some((_, Some(label))) = localized {
                        param.as_mut().u.bd.u.nameptr = label.as_ptr();
                    }
                    add(param)
                })?;
            }
            Kind::Integer(..) => {
                let def = ae::SliderDef::setup(|slider| {
                    slider.set_slider_min(slider_min as i32);
                    slider.set_slider_max(slider_max as i32);
                    slider.set_valid_min(min as i32);
                    slider.set_valid_max(max as i32);
                    slider.set_default(default as i32);
                    // 旧プロジェクトに追加されるスライダーでは 0 が旧値の参照を表す。
                    slider.set_value(if spec.id == Octaves {
                        0
                    } else {
                        default as i32
                    });
                });
                params.add_customized(spec.id, spec.en, def, add)?;
            }
            Kind::Number(.., precision) | Kind::Percent(.., precision) => {
                let def = ae::FloatSliderDef::setup(|slider| {
                    slider.set_slider_min(slider_min as f32);
                    slider.set_slider_max(slider_max as f32);
                    slider.set_valid_min(min as f32);
                    slider.set_valid_max(max as f32);
                    slider.set_default(default);
                    slider.set_value(default);
                    slider.set_precision(precision);
                    if matches!(spec.kind, Kind::Percent(..)) {
                        slider.set_display_flags(ae::ValueDisplayFlag::PERCENT);
                    }
                });
                params.add_customized(spec.id, spec.en, def, add)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn ae_value(params: &ae::Parameters<Id>, id: Id) -> Result<f64, ae::Error> {
    let param = params.get(id)?;
    ae_param_value(&param, id)
}

pub(crate) fn ae_value_at(
    params: &ae::Parameters<Id>,
    id: Id,
    time: i32,
    step: i32,
    scale: u32,
) -> Result<f64, ae::Error> {
    let param = params.get_at(id, Some(time), Some(step), Some(scale))?;
    ae_param_value(&param, id)
}

fn ae_param_value(param: &ae::ParamDef, id: Id) -> Result<f64, ae::Error> {
    let value = match id.spec().kind {
        Kind::Menu(..) => f64::from(param.as_popup()?.value()),
        Kind::Checkbox(..) => f64::from(u8::from(param.as_checkbox()?.value())),
        Kind::Integer(..) => f64::from(param.as_slider()?.value()),
        Kind::Number(..) | Kind::Percent(..) => param.as_float_slider()?.value(),
        Kind::GroupStart { .. } | Kind::GroupEnd | Kind::Button | Kind::Graph => {
            return Err(ae::Error::InvalidParms);
        }
    };
    Ok(checked(id, value))
}

#[cfg(all(windows, feature = "cuda"))]
pub(crate) fn premiere_gpu_value(id: Id, raw: f64) -> f64 {
    // VideoSegmentSuite の選択肢は 0 始まり、PF_ParamDef の選択肢は 1 始まり。
    let value = if matches!(id.spec().kind, Kind::Menu(..)) {
        raw + 1.0
    } else {
        raw
    };
    checked(id, value)
}

pub(crate) fn follow_sample_ticks(center: i64, scale: u64) -> [i64; 2] {
    let offset = (scale as f64 * FOLLOW_SAMPLE_SECONDS).round().max(1.0) as i64;
    [center.saturating_sub(offset), center.saturating_add(offset)]
}

fn reset_fields(parameter_index: usize) -> Option<&'static [Spec]> {
    let index = parameter_index.checked_sub(1)?;
    if !matches!(SPECS.get(index)?.kind, Kind::Button) {
        return None;
    }
    let before = &SPECS[..index];
    let start = before
        .iter()
        .rposition(|spec| matches!(spec.kind, Kind::GroupStart { collapsed: true }))?;
    Some(&before[start + 1..])
}

fn write_value(params: &mut ae::Parameters<Id>, spec: Spec, value: f64) -> Result<(), ae::Error> {
    if spec.id == LegacyOctaves
        || matches!(
            spec.kind,
            Kind::GroupStart { .. } | Kind::GroupEnd | Kind::Button | Kind::Graph
        )
    {
        return Ok(());
    }
    let mut param = params.get_mut(spec.id)?;
    if ae_param_value(&param, spec.id)? == value {
        return Ok(());
    }
    // 型ごとの setter が、現在時刻の値を反映する CHANGED_VALUE を設定する。
    match spec.kind {
        Kind::Menu(..) => {
            param.as_popup_mut()?.set_value(value as i32);
        }
        Kind::Checkbox(..) => {
            param.as_checkbox_mut()?.set_value(value != 0.0);
        }
        Kind::Integer(..) => {
            param.as_slider_mut()?.set_value(value as i32);
        }
        Kind::Number(..) | Kind::Percent(..) => {
            param.as_float_slider_mut()?.set_value(value);
        }
        Kind::GroupStart { .. } | Kind::GroupEnd | Kind::Button | Kind::Graph => unreachable!(),
    }
    Ok(())
}

pub(crate) fn write_duration(
    params: &mut ae::Parameters<Id>,
    percent: f64,
) -> Result<(), ae::Error> {
    write_value(params, *Duration.spec(), percent)
}

pub(crate) fn duration_percent(percent: f64) -> f64 {
    checked(Duration, percent)
}

pub(crate) fn may_change_visibility(parameter_index: usize) -> bool {
    parameter_index
        .checked_sub(1)
        .and_then(|index| SPECS.get(index))
        .is_some_and(|spec| matches!(spec.kind, Kind::Menu(..) | Kind::Button))
}

pub(crate) fn parameter_changed(
    params: &mut ae::Parameters<Id>,
    parameter_index: usize,
    beat_origin: Option<f64>,
) -> Result<(), ae::Error> {
    if let Some(seconds) = beat_origin {
        write_value(params, *BeatOrigin.spec(), checked(BeatOrigin, seconds))?;
    } else if params.index(Preset) == Some(parameter_index) {
        let selection = ae_value(params, Preset)? as i32;
        if let Some(values) = preset_values(selection) {
            let preserve_time_origin = ae_value(params, SpeedUnit)? == BPM_UNIT;
            for &spec in SPECS.iter().filter(|spec| match spec.id {
                Preset | Amount | SpeedUnit | Tempo | BeatInterval | BeatOrigin
                | SharedEventStart | AutoZoom => false,
                TimeOrigin => !preserve_time_origin,
                _ => true,
            }) {
                let value = preset_value(values, spec);
                write_value(params, spec, value)?;
            }
            // メニューを選択待ちへ戻す。同じプリセットを繰り返し適用できる。
            write_value(params, *Preset.spec(), Preset.spec().initial_value())?;
        }
    } else if let Some(fields) = reset_fields(parameter_index) {
        for &spec in fields {
            write_value(params, spec, spec.reset_value())?;
        }
    }
    Ok(())
}

pub(crate) fn visibility(
    params: &ae::Parameters<Id>,
    input: ae::InData,
    plugin: Option<ae::aegp::PluginId>,
) -> Result<(), ae::Error> {
    if input.is_premiere() {
        for spec in SPECS {
            if matches!(spec.show, Always) {
                continue;
            }
            let hidden = matches!(spec.id, TimeOrigin | RandomizeByIndex)
                || !shown(spec.show, |id| ae_value(params, id))?;
            let param = params.get(spec.id)?;
            if param.ui_flags().contains(ae::ParamUIFlags::INVISIBLE) == hidden {
                continue;
            }
            // PF_UpdateParamUI はホスト所有の定義を編集せず、そのコピーを渡す。
            let mut definition = *param.as_ref();
            let mut update = ae::ParamDef::from_raw(input, &mut definition, param.index());
            update.set_ui_flag(ae::ParamUIFlags::INVISIBLE, hidden);
            update.update_param_ui()?;
        }
    } else if let Some(plugin) = plugin {
        let effect = input.effect().aegp_effect(plugin)?;
        let streams = ae::aegp::suites::Stream::new()?;
        let dynamic = ae::aegp::suites::DynamicStream::new()?;
        for spec in SPECS {
            if matches!(spec.show, Always) {
                continue;
            }
            let hidden = !shown(spec.show, |id| ae_value(params, id))?;
            let index = params.index(spec.id).ok_or(ae::Error::InvalidIndex)?;
            let stream =
                streams.new_effect_stream_by_index(effect.as_ptr(), plugin, index as i32)?;
            let flag = ae::aegp::DynamicStreamFlags::Hidden;
            if dynamic
                .dynamic_stream_flags(stream.as_ptr())?
                .contains(flag)
                != hidden
            {
                dynamic.set_dynamic_stream_flag(stream.as_ptr(), flag, false, hidden)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinejolt_core::Rect;

    const BOUNDS: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    fn with_params(test: impl FnOnce(&mut ae::Parameters<Id>)) {
        let mut raw = vec![unsafe { std::mem::zeroed::<ae::sys::PF_ParamDef>() }; SPECS.len() + 1];
        let mut map = std::collections::HashMap::new();
        for (i, spec) in SPECS.iter().enumerate() {
            let index = i + 1;
            let default = spec.initial_value();
            let type_ = match spec.kind {
                Kind::Menu(..) => {
                    raw[index].u.pd.value = default as i32;
                    ae::ParamType::PopUp
                }
                Kind::Integer(..) => {
                    raw[index].u.sd.value = default as i32;
                    ae::ParamType::Slider
                }
                Kind::Number(..) | Kind::Percent(..) => {
                    raw[index].u.fs_d.value = default;
                    ae::ParamType::FloatSlider
                }
                Kind::Checkbox(enabled) => {
                    raw[index].u.bd.value = i32::from(enabled);
                    ae::ParamType::CheckBox
                }
                Kind::Graph => ae::ParamType::NoData,
                Kind::Button => ae::ParamType::Button,
                _ => continue,
            };
            raw[index].param_type = type_.into();
            map.insert(spec.id, ae::ParamMapInfo { index, type_ });
        }
        let ptrs: Vec<_> = raw.iter_mut().map(std::ptr::from_mut).collect();
        let input = unsafe { std::mem::zeroed::<ae::sys::PF_InData>() };
        let mut params = ae::Parameters::with_params(&input, &ptrs, Some(&map), ptrs.len());
        test(&mut params);
    }

    fn set_menu(params: &mut ae::Parameters<Id>, id: Id, selection: i32) {
        params
            .get_mut(id)
            .unwrap()
            .as_popup_mut()
            .unwrap()
            .set_value(selection);
    }

    fn select_preset(params: &mut ae::Parameters<Id>, selection: i32) {
        set_menu(params, Preset, selection);
        parameter_changed(params, Preset.parameter_index(), None).unwrap();
    }

    fn set_slider(params: &mut ae::Parameters<Id>, id: Id, value: i32) {
        params
            .get_mut(id)
            .unwrap()
            .as_slider_mut()
            .unwrap()
            .set_value(value);
    }

    fn set_float(params: &mut ae::Parameters<Id>, id: Id, value: f64) {
        // ホストに現在値が既に設定された状態を作る。プラグインの変更フラグは立てない。
        params.get_mut(id).unwrap().as_mut().u.fs_d.value = value;
    }

    fn read_params(params: &ae::Parameters<Id>) -> Settings {
        read(|id| ae_value(params, id)).unwrap()
    }

    #[test]
    fn beat_intervals_reproduce_the_equivalent_hz_render() {
        with_params(|params| {
            select_preset(params, 3);
            set_menu(params, SharedEventStart, 2);
            let slide =
                |settings: Settings, seconds| settings.prepare(seconds, BOUNDS, [1.0; 2]).slide;
            for (interval, hz) in [(6, 2.0), (8, 1.0), (3, 6.0), (2, 8.0)] {
                set_menu(params, SpeedUnit, 1);
                set_float(params, Frequency, hz);
                let hertz = read_params(params);
                set_menu(params, SpeedUnit, 2);
                set_menu(params, BeatInterval, interval);
                let beats = read_params(params);
                assert_eq!(beats.motion.frequency, hz);
                for seconds in [2.21, -0.375, 0.25, 0.08, 0.69, 2.21] {
                    assert_eq!(slide(hertz, seconds), slide(beats, seconds));
                }
            }
        });
    }

    #[test]
    fn auto_zoom_survives_preset_and_scale_reset_but_resets_with_slide() {
        with_params(|params| {
            assert_eq!(read_params(params).auto_zoom, 0.0);
            set_float(params, AutoZoom, 67.0);
            select_preset(params, 3);
            assert_eq!(ae_value(params, AutoZoom).unwrap(), 67.0);
            parameter_changed(params, ScaleReset.parameter_index(), None).unwrap();
            assert_eq!(ae_value(params, AutoZoom).unwrap(), 67.0);
            parameter_changed(params, SlideReset.parameter_index(), None).unwrap();
            assert_eq!(read_params(params).auto_zoom, 0.0);
        });
    }

    #[test]
    fn beat_settings_survive_presets_and_reset_with_time_settings() {
        with_params(|params| {
            set_menu(params, SpeedUnit, 2);
            set_menu(params, TimeOrigin, 2);
            set_float(params, Tempo, 150.0);
            set_menu(params, BeatInterval, 4);
            set_menu(params, SharedEventStart, 2);
            let visible = |params: &ae::Parameters<Id>, id: Id| {
                shown(id.spec().show, |id| ae_value(params, id)).unwrap()
            };
            // A supervised button callback supplies the current effect time.
            parameter_changed(params, SetBeatOrigin.parameter_index(), Some(-0.125)).unwrap();
            assert!(visible(params, BeatOrigin));
            assert!(!visible(params, SharedEventStart));
            select_preset(params, 3);
            assert_eq!(ae_value(params, TimeOrigin).unwrap(), 2.0);
            assert!(visible(params, SharedEventStart));
            assert!(!visible(params, Frequency));
            let motion = read_params(params).motion;
            let beat = motion.beat.unwrap();
            assert_eq!(motion.frequency, 5.0);
            assert_eq!(beat.origin_seconds, -0.125);
            assert!(!beat.on_beat);
            set_menu(params, SpeedUnit, 1);
            assert!(visible(params, Frequency));
            assert!(!visible(params, Tempo));
            assert!((read_params(params).motion.frequency - 2.2).abs() < 1e-6);
            set_menu(params, SpeedUnit, 2);
            assert_eq!(
                read_params(params).motion.beat.unwrap().origin_seconds,
                -0.125
            );

            parameter_changed(params, TimeReset.parameter_index(), None).unwrap();
            assert_eq!(read_params(params).motion.mode, Mode::Static);
            assert!(!visible(params, SpeedUnit));
            assert!(!visible(params, BeatOrigin));
            assert!(read_params(params).motion.beat.is_none());
            set_menu(params, Mode, 2);
            set_menu(params, SpeedUnit, 2);
            let reset = read_params(params).motion;
            assert_eq!(reset.frequency, 2.0);
            assert_eq!(reset.beat.unwrap().origin_seconds, 0.0);
            assert!(reset.beat.unwrap().on_beat);
        });
    }

    #[cfg(all(windows, feature = "cuda"))]
    #[test]
    fn premiere_gpu_uses_the_selected_beat_origin_and_division() {
        let settings = read(|id| {
            let value = match id {
                Mode => premiere_gpu_value(id, 2.0),         // Hold
                SpeedUnit => premiere_gpu_value(id, 1.0),    // BPM
                BeatInterval => premiere_gpu_value(id, 3.0), // Half a beat
                BeatOrigin => premiere_gpu_value(id, 0.125),
                Sync => premiere_gpu_value(id, 100.0),
                Duration => premiere_gpu_value(id, 25.0),
                SlideX => premiere_gpu_value(id, 10.0),
                _ => id.spec().initial_value(),
            };
            Ok::<_, std::convert::Infallible>(value)
        })
        .unwrap();
        let slide = |seconds| settings.prepare(seconds, BOUNDS, [1.0; 2]).slide[0];
        assert_ne!(slide(0.125), 0.0);
        assert_eq!(slide(0.25), 0.0);
        assert_ne!(slide(0.375), 0.0);
        assert_ne!(slide(-0.125), 0.0);
    }

    #[test]
    fn graph_drag_commits_the_duration_once_in_its_own_context() {
        use ae::sys::*;
        with_params(|params| {
            set_menu(params, Mode, 2);
            let original_speed = ae_value(params, Frequency).unwrap();
            let original_duration = ae_value(params, Duration).unwrap();
            let input = unsafe { std::mem::zeroed::<PF_InData>() };
            let mut context = unsafe { std::mem::zeroed::<PF_Context>() };
            context.w_type = PF_Window_EFFECT as _;
            let mut other = context;
            let fire = |params: &mut ae::Parameters<Id>,
                        context: &mut PF_Context,
                        kind,
                        x,
                        released| {
                let mut handle = std::ptr::from_mut(context);
                let mut raw = unsafe { std::mem::zeroed::<PF_EventExtra>() };
                raw.contextH = &mut handle;
                raw.e_type = kind;
                raw.effect_win.index = params.index(TimeGraph).unwrap() as _;
                raw.effect_win.area = PF_EA_CONTROL as _;
                raw.effect_win.current_frame = PF_Rect {
                    left: 20,
                    right: 355,
                    top: 14,
                    bottom: 160,
                };
                raw.u.do_click.screen_point = PF_Point { h: x, v: 137 };
                raw.u.do_click.last_time = released;
                let mut event = ae::EventExtra::from_raw(&mut raw);
                crate::time_graph::event(ae::InData::from_raw(&input), params, &mut event, None)
                    .unwrap();
                ae::EventOutFlags::from_bits_truncate(raw.evt_out_flags)
            };

            fire(params, &mut context, PF_Event_DO_CLICK, 231, 0);
            let preview = fire(params, &mut context, PF_Event_DRAG, 275, 0);
            assert!(preview.contains(ae::EventOutFlags::NEVER_UPDATE));
            assert_eq!(ae_value(params, Duration).unwrap(), original_duration);
            assert!(params.get(Duration).unwrap().change_flags().is_empty());

            fire(params, &mut other, PF_Event_DRAG, 203, 1);
            assert_eq!(ae_value(params, Duration).unwrap(), original_duration);
            fire(params, &mut context, PF_Event_DRAG, 203, 1);
            // グラフ左端 62、右端 344 の中点は 203。半周期に一度だけ確定する。
            assert_eq!(ae_value(params, Duration).unwrap(), 50.0);
            assert!(
                params
                    .get(Duration)
                    .unwrap()
                    .change_flags()
                    .contains(ae::ChangeFlag::CHANGED_VALUE)
            );
            assert_eq!(ae_value(params, Frequency).unwrap(), original_speed);
            fire(params, &mut context, PF_Event_DRAG, 344, 1);
            assert_eq!(ae_value(params, Duration).unwrap(), 50.0);
        });
    }

    #[test]
    fn preset_writes_editable_values_preserves_global_amount_and_can_be_reapplied() {
        with_params(|params| {
            set_float(params, Amount, 42.0);
            set_float(params, Ev, 3.0);
            set_float(params, BlurSize, 25.0);
            set_menu(params, TimeOrigin, 2);
            select_preset(params, 5);
            assert_eq!(ae_value(params, TimeOrigin).unwrap(), 1.0);
            assert_eq!(ae_value(params, Preset).unwrap(), 1.0);
            assert_eq!(ae_value(params, Amount).unwrap(), 42.0);
            assert_eq!(ae_value(params, Ev).unwrap(), 0.5);
            assert_eq!(ae_value(params, BlurSize).unwrap(), 0.0);
            assert_eq!(ae_value(params, RedShift).unwrap(), -72.0);
            assert_eq!(ae_value(params, BlueShift).unwrap(), 72.0);
            let flags = unsafe { params.get(RedShift).unwrap().as_ref().uu.change_flags };
            assert_eq!(flags, ae::ChangeFlag::CHANGED_VALUE.bits());
            let flags = unsafe { params.get(Amount).unwrap().as_ref().uu.change_flags };
            assert_eq!(flags, 0);
            let settings = read_params(params);
            assert!((0..120).any(|frame| {
                settings
                    .prepare(f64::from(frame) / 60.0, BOUNDS, [1.0; 2])
                    .rgb_offset_x
                    != [0.0; 3]
            }));

            set_float(params, SlidePercentX, 0.0);
            set_float(params, SlidePercentY, 0.0);
            set_float(params, RedShift, 0.0);
            set_float(params, BlueShift, 0.0);
            set_float(params, ZoomSize, 0.0);
            set_float(params, Ev, 0.0);
            let edited = read_params(params);
            assert!((0..120).all(|frame| {
                edited
                    .prepare(f64::from(frame) / 60.0, BOUNDS, [1.0; 2])
                    .identity()
            }));
            select_preset(params, 5);
            assert!(ae_value(params, BlueShift).unwrap() > 0.0);
        });
    }

    #[test]
    fn switching_slide_units_preserves_both_values_and_shows_the_active_pair() {
        with_params(|params| {
            set_menu(params, Mode, 5);
            set_float(params, SlideX, 40.0);
            set_float(params, SlideY, -15.0);
            set_float(params, SlidePercentX, 12.5);
            set_float(params, SlidePercentY, -25.0);

            for (unit, pair, expected) in [
                (1, [SlideX, SlideY], [40.0, -15.0]),
                (2, [SlidePercentX, SlidePercentY], [240.0, -270.0]),
                (1, [SlideX, SlideY], [40.0, -15.0]),
                (2, [SlidePercentX, SlidePercentY], [240.0, -270.0]),
            ] {
                set_menu(params, SlideUnit, unit);
                parameter_changed(params, SlideUnit.parameter_index(), None).unwrap();
                let plan = read_params(params).prepare(0.0, BOUNDS, [1.0; 2]);
                assert_eq!(plan.slide, expected);
                for id in [SlideX, SlideY, SlidePercentX, SlidePercentY] {
                    let is_shown = shown(id.spec().show, |id| ae_value(params, id)).unwrap();
                    assert_eq!(is_shown, pair.contains(&id));
                    let flags = unsafe { params.get(id).unwrap().as_ref().uu.change_flags };
                    assert_eq!(flags, 0);
                }
            }
            parameter_changed(params, SlideReset.parameter_index(), None).unwrap();
            assert_eq!(ae_value(params, SlideUnit).unwrap(), 1.0);
            assert!(
                read_params(params)
                    .prepare(0.0, BOUNDS, [1.0; 2])
                    .identity()
            );
            set_menu(params, SlideUnit, 2);
            assert!(
                read_params(params)
                    .prepare(0.0, BOUNDS, [1.0; 2])
                    .identity()
            );
        });
    }

    #[test]
    fn group_reset_stops_time_variation_and_neutralizes_only_the_requested_effect() {
        with_params(|params| {
            set_float(params, SlideX, 20.0);
            set_float(params, SlideY, 35.0);
            set_float(params, Amount, 42.0);
            set_float(params, Degrees, 42.0);
            assert_eq!(read_params(params).motion.mode, Mode::Wiggle);
            parameter_changed(params, TimeReset.parameter_index(), None).unwrap();
            let still = read_params(params);
            assert_eq!(still.motion.mode, Mode::Static);
            assert_eq!(
                still.slide.value.distance,
                SlideDistance::Pixels([20.0, 35.0])
            );
            assert_eq!(still.rotation.value.degrees, 42.0);
            let flags = unsafe { params.get(SlideX).unwrap().as_ref().uu.change_flags };
            assert_eq!(flags, 0);
            parameter_changed(params, SlideReset.parameter_index(), None).unwrap();
            let after = read_params(params);
            assert_eq!(after.slide.value.distance, SlideDistance::Pixels([0.0; 2]));
            assert_eq!(after.rotation.value.degrees, 42.0);
            assert_eq!(ae_value(params, Amount).unwrap(), 42.0);
            let flags = unsafe { params.get(SlideX).unwrap().as_ref().uu.change_flags };
            assert_eq!(flags, ae::ChangeFlag::CHANGED_VALUE.bits());
        });
    }

    #[test]
    fn shutter_settings_follow_the_selected_preset_or_group_reset() {
        with_params(|params| {
            set_float(params, Amount, 42.0);
            set_float(params, SlideX, 20.0);
            set_float(params, ShutterAngle, 360.0);
            set_float(params, ShutterPhase, 40.0);
            set_slider(params, ShutterSamples, 16);

            parameter_changed(params, MotionBlurReset.parameter_index(), None).unwrap();
            let shutter = [ShutterAngle, ShutterPhase, ShutterSamples];
            assert_eq!(
                shutter.map(|id| ae_value(params, id).unwrap()),
                [0.0, -90.0, 8.0]
            );
            assert_eq!(ae_value(params, SlideX).unwrap(), 20.0);
            assert_eq!(ae_value(params, Amount).unwrap(), 42.0);

            for (selection, expected) in [
                (5, [45.0, -90.0, 32.0]),
                (2, [0.0, -90.0, 32.0]),
                (3, [0.0, -90.0, 8.0]),
            ] {
                select_preset(params, selection);
                assert_eq!(shutter.map(|id| ae_value(params, id).unwrap()), expected);
            }
        });
    }

    #[test]
    fn rgb_reset_neutralizes_scale_shift_and_follow_together() {
        with_params(|params| {
            select_preset(params, 8);
            set_float(params, RedShift, -4.0);
            set_float(params, FollowStrength, 70.0);
            assert!(
                !read_params(params)
                    .prepare(0.0, BOUNDS, [1.0; 2])
                    .identity()
            );
            parameter_changed(params, RgbReset.parameter_index(), None).unwrap();
            let after = read_params(params);
            assert!(!after.follows_slide());
            assert!(after.prepare(0.0, BOUNDS, [1.0; 2]).identity());
        });
    }

    #[test]
    fn presets_render_distinct_motion_and_color_behaviors() {
        with_params(|params| {
            let names = [
                "Handheld",
                "Punch",
                "Bass Hit",
                "RGB Glitch",
                "Film Jitter",
                "Earthquake",
                "Chromatic Lens",
                "Strobe",
            ];
            let menu = match Preset.spec().kind {
                Kind::Menu(en, _) => en,
                _ => unreachable!(),
            };
            assert_eq!(&menu[1..], &names);
            let frames: [Vec<_>; 8] = std::array::from_fn(|index| {
                select_preset(params, index as i32 + 2);
                let settings = read_params(params);
                (0..1440)
                    .map(|frame| settings.prepare(f64::from(frame) / 120.0, BOUNDS, [1.0; 2]))
                    .collect()
            });
            for (index, plans) in frames.iter().enumerate() {
                assert!(
                    plans.iter().any(|plan| !plan.identity()),
                    "プリセット {index} が中立"
                );
            }
            let [handheld, punch, bass, glitch, film, quake, lens, strobe] = &frames;
            let peak_slide = |plans: &[kinejolt_core::FramePlan]| {
                plans
                    .iter()
                    .map(|p| p.slide[0].hypot(p.slide[1]))
                    .fold(0.0, f32::max)
            };
            assert!((50.0..=96.0_f32.hypot(54.0) + 0.01).contains(&peak_slide(handheld)));
            assert!(peak_slide(quake) > 250.0);
            assert!(punch.iter().any(|plan| plan.inverse_rotation[0] < 0.6));
            assert!(bass.iter().any(|plan| plan.inverse_rotation[0] < 0.55));
            assert!(glitch.iter().any(|plan| plan.rgb_offset_x[0].abs() > 50.0));
            assert!(glitch.iter().any(|plan| plan.inverse_rotation[0] < 0.58));
            assert!(glitch.iter().all(|plan| plan.blur == [0.0; 4]));
            assert!(glitch.iter().any(|plan| plan.exposure > 1.1));
            assert!(glitch.iter().any(|plan| plan.exposure < 0.9));
            for plans in [punch, glitch] {
                assert!(plans.iter().any(|plan| plan.slide[0].abs() > 670.0));
                assert!(plans.iter().any(|plan| plan.slide[1].abs() > 375.0));
            }
            assert!(punch.iter().filter(|p| p.identity()).count() > punch.len() / 2);
            assert!(glitch.iter().filter(|p| !p.identity()).count() > glitch.len() / 2);
            assert!(film.windows(2).any(|pair| pair[0].slide != pair[1].slide));
            assert!(film.windows(2).any(|pair| pair[0].slide == pair[1].slide));

            let gradient = |x, _| [x as f32 / 1920.0; 4];
            assert!(bass.iter().any(|plan| {
                let [red, _, blue, _] = plan.pixel(1400, 400, gradient);
                let [left_red, _, left_blue, _] = plan.pixel(519, 400, gradient);
                plan.inverse_rotation[0] < 0.95 && (red - blue) * (left_red - left_blue) < 0.0
            }));
            assert!(
                lens.iter()
                    .all(|p| p.rgb_inverse_scale == lens[0].rgb_inverse_scale)
            );
            assert!(
                lens.iter()
                    .all(|p| p.slide == [0.0; 2] && p.rgb_offset_x == [0.0; 3])
            );
            assert!(strobe.iter().all(|p| p.slide == [0.0; 2]));
            assert!(strobe.iter().any(|p| p.exposure > 1.1));
            assert!(strobe.iter().any(|p| p.exposure < 0.9));
        });
    }

    #[test]
    fn octave_slider_uses_legacy_value_only_for_unmigrated_projects() {
        with_params(|params| {
            set_float(params, SlideX, 48.0);
            set_menu(params, LegacyOctaves, 4);
            set_slider(params, Octaves, 0);
            let motion = |params: &ae::Parameters<Id>| {
                read_params(params).prepare(0.17, BOUNDS, [1.0; 2]).slide
            };
            let saved_slide = motion(params);

            set_slider(params, Octaves, 4);
            assert_eq!(motion(params), saved_slide);
            set_slider(params, Octaves, 1);
            assert_ne!(motion(params), saved_slide);

            select_preset(params, 2);
            assert_eq!(ae_value(params, Octaves).unwrap(), 4.0);
            assert_eq!(ae_value(params, LegacyOctaves).unwrap(), 4.0);

            parameter_changed(params, TimeReset.parameter_index(), None).unwrap();
            set_menu(params, Mode, 1);
            assert_eq!(ae_value(params, Octaves).unwrap(), 2.0);
            assert_eq!(ae_value(params, LegacyOctaves).unwrap(), 4.0);
            assert_eq!(read_params(params).motion.octaves, 2);
        });
    }

    #[cfg(all(windows, feature = "cuda"))]
    #[test]
    fn premiere_gpu_distinguishes_saved_octave_choices_from_slider_values() {
        let read_octaves = |slider| {
            read(|id| {
                let value = match id {
                    Octaves => premiere_gpu_value(id, slider),
                    LegacyOctaves => premiere_gpu_value(id, 3.0),
                    _ => id.spec().initial_value(),
                };
                Ok::<_, std::convert::Infallible>(value)
            })
            .unwrap()
            .motion
            .octaves
        };
        assert_eq!(read_octaves(0.0), 4);
        assert_eq!(read_octaves(1.0), 1);
    }

    #[test]
    fn typed_values_beyond_the_slider_range_affect_the_render() {
        with_params(|params| {
            parameter_changed(params, TimeReset.parameter_index(), None).unwrap();
            set_float(params, SlideX, 4100.0);
            let after = read_params(params);
            let read = |x, _| [x as f32, 0.0, 0.0, 1.0];
            // 鏡面反復の周期は 3840 px。x=540 は 4100 px の移動後に x=280 を読む。
            assert_eq!(
                after.prepare(0.0, BOUNDS, [1.0; 2]).pixel(540, 100, read)[0],
                280.0
            );
            set_float(params, Amount, 200.0);
            set_float(params, EvAmount, 200.0);
            set_float(params, Ev, 12.0);
            let plan = read_params(params).prepare(0.0, BOUNDS, [1.0; 2]);
            assert_eq!(
                plan.pixel(540, 100, |_, _| [1.0, -1.0, 0.0, 1.0]),
                [281_474_976_710_656.0, -281_474_976_710_656.0, 0.0, 1.0]
            );
        });
    }

    #[cfg(all(windows, feature = "cuda"))]
    #[test]
    fn premiere_gpu_uses_the_host_popup_selection_for_the_drawn_frame() {
        let settings = read(|id| {
            let value = match id {
                Mode => premiere_gpu_value(id, 4.0),
                Edge => premiere_gpu_value(id, 3.0),
                SlideUnit => premiere_gpu_value(id, 1.0),
                SlidePercentY => premiere_gpu_value(id, 50.0),
                _ => id.spec().initial_value(),
            };
            Ok::<_, std::convert::Infallible>(value)
        })
        .unwrap();
        let bounds = Rect {
            right: 4,
            bottom: 4,
            ..BOUNDS
        };
        let frame = settings.prepare(1.0, bounds, [1.0; 2]);
        let source = |_, y| [y as f32, 0.0, 0.0, 1.0];
        assert_eq!(frame.pixel(1, 1, source), [0.0; 4]);
        assert_eq!(frame.pixel(1, 3, source), [1.0, 0.0, 0.0, 1.0]);
    }
}
