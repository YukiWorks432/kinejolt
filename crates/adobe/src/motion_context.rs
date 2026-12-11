use crate::{ae, controls};
use ae::AsPtr;
use controls::Id;
use kinejolt_core::Motion;

#[derive(Clone, Copy)]
pub(crate) struct MotionContext {
    pub(crate) seconds: f64,
    rate: f64,
    indices: Option<(u32, u32)>,
}

impl MotionContext {
    pub(crate) fn read(
        input: ae::InData,
        params: &ae::Parameters<Id>,
        plugin_id: Option<ae::aegp::PluginId>,
    ) -> Result<Self, ae::Error> {
        if input.is_premiere() {
            return Ok(Self {
                seconds: f64::from(input.current_time()) / f64::from(input.time_scale().max(1)),
                rate: 1.0,
                indices: None,
            });
        }

        let effect = input.effect();
        let layer = effect.layer()?;
        let comp = effect.comp_time(input.current_time(), input.time_scale())?;
        let origin = if controls::ae_value(params, Id::TimeOrigin)? == 2.0 {
            f64::from(layer.in_point(ae::aegp::TimeMode::CompTime)?)
        } else {
            0.0
        };
        let indices = if controls::ae_value(params, Id::RandomizeByIndex)? != 0.0 {
            let plugin_id = plugin_id.ok_or(ae::Error::InvalidParms)?;
            let preset = params.index(Id::Preset).ok_or(ae::Error::InvalidIndex)?;
            let index = effect_index(input, plugin_id, preset as i32)?;
            Some((layer.index()? as u32, index as u32))
        } else {
            None
        };
        Ok(Self {
            seconds: f64::from(comp) - origin,
            rate: f64::from(layer.stretch()?),
            indices,
        })
    }

    pub(crate) fn sample_time(self, layer_delta: f64) -> f64 {
        self.seconds + self.rate * layer_delta
    }

    pub(crate) fn cache_key(self, seed: i32) -> [f64; 3] {
        [self.seconds, self.rate, f64::from(seed)]
    }

    pub(crate) fn value(self, id: Id, value: f64) -> f64 {
        match (id, self.indices) {
            (Id::Seed, Some((layer, effect))) => {
                f64::from(Motion::seed_by_index(value as i32, layer, effect))
            }
            _ => value,
        }
    }
}

fn effect_index(
    input: ae::InData,
    plugin_id: ae::aegp::PluginId,
    parameter_index: i32,
) -> Result<i32, ae::Error> {
    use ae::aegp::suites::{DynamicStream, Effect, PFInterface, Stream};

    let effects = Effect::new()?;
    let streams = Stream::new()?;
    let dynamic = DynamicStream::new()?;
    let effect = PFInterface::new()?.new_effect_for_effect(input.effect_ref(), plugin_id)?;

    // エフェクト直下のパラメーターをたどり、エフェクトの適用順を読む。
    // 取得後のいずれかの呼び出しが失敗しても、各解放を試みて SDK エラーを返す。
    let index = streams
        .new_effect_stream_by_index(effect.as_ptr(), plugin_id, parameter_index)
        .and_then(|mut parameter| {
            parameter.set_owned(false);
            let index = dynamic
                .new_parent_stream_ref(parameter.as_ptr(), plugin_id)
                .and_then(|mut parent| {
                    parent.set_owned(false);
                    let index = dynamic.stream_index_in_parent(parent.as_ptr());
                    streams.dispose_stream(&mut parent).and(index)
                });
            streams.dispose_stream(&mut parameter).and(index)
        });
    effects.dispose_effect(effect.as_ptr()).and(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinejolt_core::Settings;

    #[test]
    fn index_randomization_varies_the_waveform_and_preserves_repeatability() {
        let waveform = |indices, seed| {
            let context = MotionContext {
                seconds: 0.0,
                rate: 1.0,
                indices,
            };
            let mut settings = Settings::default();
            settings.motion.seed = context.value(Id::Seed, f64::from(seed)) as i32;
            [0.0, 0.125, 0.5, 1.75].map(|time| settings.time_signals(time))
        };

        let original = waveform(Some((1, 2)), 13);
        assert_eq!(original, waveform(Some((1, 2)), 13));
        assert_ne!(original, waveform(Some((2, 2)), 13));
        assert_ne!(original, waveform(Some((1, 3)), 13));
        assert_ne!(original, waveform(Some((2, 1)), 13));
        assert_ne!(original, waveform(Some((1, 2)), 14));
        let mut manual = Settings::default();
        manual.motion.seed = 13;
        assert_eq!(
            waveform(None, 13),
            [0.0, 0.125, 0.5, 1.75].map(|time| manual.time_signals(time))
        );
    }

    #[test]
    fn subframe_sampling_uses_the_selected_origin_and_comp_clock_rate() {
        // コンポ時刻が 6 秒、イン点が 4 秒、レイヤーの伸縮率が 200%。
        let comp = MotionContext {
            seconds: 6.0,
            rate: 2.0,
            indices: None,
        };
        let layer = MotionContext {
            seconds: 2.0,
            ..comp
        };
        assert_eq!(comp.sample_time(-0.125), 5.75);
        assert_eq!(layer.sample_time(-0.125), 1.75);
    }
}
