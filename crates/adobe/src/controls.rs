use crate::{ae, locale};
use kinejolt_core::{
    Blur as BlurShape, Edge, Exposure as ExposureGain, ExposureDirection, FOLLOW_SAMPLE_SECONDS,
    Mode, Motion, Operator, Rotation, Scale, Settings, Slide as Translation, SlideSample,
    SpatialRgb,
};

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Id {
    Preset = 1000,
    Amount = 1001,
    Mode = 1002,
    Frequency = 1003,
    Duration = 1004,
    Probability = 1005,
    Attack = 1006,
    Decay = 1007,
    Randomness = 1008,
    Minimum = 1009,
    Sync = 1010,
    Octaves = 1011,
    Seed = 1012,
    Slide = 1013,
    SlideAmount = 1014,
    SlideRate = 1015,
    SlideSeed = 1016,
    SlideX = 1017,
    SlideY = 1018,
    Rotate = 1019,
    RotateAmount = 1020,
    RotateRate = 1021,
    RotateSeed = 1022,
    Degrees = 1023,
    Zoom = 1024,
    ZoomAmount = 1025,
    ZoomRate = 1026,
    ZoomSeed = 1027,
    ZoomSize = 1028,
    Rgb = 1029,
    RgbAmount = 1030,
    RgbRate = 1031,
    RgbSeed = 1032,
    RgbScale = 1033,
    RgbCenterX = 1034,
    RgbCenterY = 1035,
    RedScale = 1036,
    GreenScale = 1037,
    BlueScale = 1038,
    RgbShift = 1039,
    ShiftAngle = 1040,
    RedShift = 1041,
    GreenShift = 1042,
    BlueShift = 1043,
    Follow = 1044,
    FollowStrength = 1045,
    Blur = 1046,
    BlurAmount = 1047,
    BlurRate = 1048,
    BlurSeed = 1049,
    BlurSize = 1050,
    Exposure = 1051,
    EvAmount = 1052,
    EvRate = 1053,
    EvSeed = 1054,
    Ev = 1055,
    Edge = 1056,
    SeamBlur = 1057,
    SeamWidth = 1058,
    SlideDirection = 1059,
    SlideSpread = 1060,
    RotationCenterX = 1061,
    RotationCenterY = 1062,
    ZoomShrink = 1063,
    ZoomCenterX = 1064,
    ZoomCenterY = 1065,
    BlurDirection = 1066,
    BlurAspect = 1067,
    EvDirection = 1068,
    TimeTopic = 1069,
    TimeReset = 1070,
    TimeEnd = 1071,
    SlideTopic = 1072,
    SlideReset = 1073,
    SlideEnd = 1074,
    RotationTopic = 1075,
    RotationReset = 1076,
    RotationEnd = 1077,
    ScaleTopic = 1078,
    ScaleReset = 1079,
    ScaleEnd = 1080,
    RgbTopic = 1081,
    RgbReset = 1082,
    RgbEnd = 1083,
    BlurTopic = 1084,
    BlurReset = 1085,
    BlurEnd = 1086,
    ExposureTopic = 1087,
    ExposureReset = 1088,
    ExposureEnd = 1089,
    EdgeTopic = 1090,
    EdgeReset = 1091,
    EdgeEnd = 1092,
}
use Id::*;

#[derive(Clone, Copy)]
enum Kind {
    Menu(&'static [&'static str], &'static [&'static str]),
    Switch,
    Number(f64, f64, f64, i16),
    Percent(f64, f64, f64, i16),
    Integer(f64, f64, f64),
    GroupStart,
    GroupEnd,
    Reset,
}

#[derive(Clone, Copy)]
enum Show {
    Always,
    Manual,
    Animated,
    Wiggle,
    Events,
    Impulses,
    Enabled(Id),
    Rate(Id),
    RgbField(Id),
    Seam,
}
use Show::{Always, Animated, Enabled, Events, Impulses, Manual, Rate, RgbField, Seam, Wiggle};

#[derive(Clone, Copy)]
struct Spec {
    id: Id,
    en: &'static str,
    ja: &'static str,
    kind: Kind,
    show: Show,
}

impl Spec {
    const fn topic(id: Id, en: &'static str, ja: &'static str) -> Self {
        Self {
            id,
            en,
            ja,
            kind: Kind::GroupStart,
            show: Always,
        }
    }

    const fn end(id: Id) -> Self {
        Self {
            id,
            en: "",
            ja: "",
            kind: Kind::GroupEnd,
            show: Always,
        }
    }

    const fn reset(id: Id) -> Self {
        Self {
            id,
            en: "Reset",
            ja: "リセット",
            kind: Kind::Reset,
            show: Manual,
        }
    }
}

const MODE_EN: [&str; 5] = ["Wiggle", "Burst", "Hold", "Spike", "Static"];
const MODE_JA: [&str; 5] = ["ウィグル", "バースト", "保持", "スパイク", "静止"];
const EDGE_EN: [&str; 4] = ["Unfold", "Repeat", "Clamp", "Transparent"];
const EDGE_JA: [&str; 4] = ["鏡面反復", "反復", "端を延長", "透明"];
const EV_EN: [&str; 3] = ["Both", "Brighten", "Darken"];
const EV_JA: [&str; 3] = ["明暗両方", "明るく", "暗く"];
const OCTAVES: [&str; 4] = ["1", "2", "3", "4"];
const PRESET_EN: [&str; 11] = [
    "Manual",
    "Handheld",
    "Punch",
    "Bass Hit",
    "RGB Glitch",
    "Film Jitter",
    "Earthquake",
    "Micro Shake",
    "Chromatic Lens",
    "Dream Pulse",
    "Strobe",
];
const PRESET_JA: [&str; 11] = [
    "手動",
    "手持ち",
    "パンチ",
    "ベースヒット",
    "RGB グリッチ",
    "フィルムの揺れ",
    "地震",
    "微振動",
    "レンズの色収差",
    "ドリームパルス",
    "ストロボ",
];

const SPECS: &[Spec] = &[
    Spec {
        id: Preset,
        en: "Preset",
        ja: "プリセット",
        kind: Kind::Menu(&PRESET_EN, &PRESET_JA),
        show: Always,
    },
    Spec {
        id: Amount,
        en: "Amount",
        ja: "強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec::topic(TimeTopic, "Time Settings", "時間設定"),
    Spec {
        id: Mode,
        en: "Time Mode",
        ja: "時間モード",
        kind: Kind::Menu(&MODE_EN, &MODE_JA),
        show: Manual,
    },
    Spec {
        id: Frequency,
        en: "Speed (Hz)",
        ja: "速度 (Hz)",
        kind: Kind::Number(0.5, 8.0, 3.0, 1),
        show: Animated,
    },
    Spec {
        id: Duration,
        en: "Duration",
        ja: "持続時間",
        kind: Kind::Percent(5.0, 100.0, 60.0, 0),
        show: Events,
    },
    Spec {
        id: Probability,
        en: "Probability",
        ja: "発生確率",
        kind: Kind::Percent(0.0, 100.0, 100.0, 0),
        show: Events,
    },
    Spec {
        id: Attack,
        en: "Attack",
        ja: "立ち上がり",
        kind: Kind::Percent(0.0, 100.0, 15.0, 0),
        show: Impulses,
    },
    Spec {
        id: Decay,
        en: "Decay",
        ja: "減衰",
        kind: Kind::Percent(0.0, 100.0, 45.0, 0),
        show: Impulses,
    },
    Spec {
        id: Randomness,
        en: "Randomness",
        ja: "ばらつき",
        kind: Kind::Percent(0.0, 100.0, 70.0, 0),
        show: Animated,
    },
    Spec {
        id: Minimum,
        en: "Minimum Amplitude",
        ja: "最小振幅",
        kind: Kind::Percent(0.0, 100.0, 10.0, 0),
        show: Animated,
    },
    Spec {
        id: Sync,
        en: "Sync",
        ja: "同期率",
        kind: Kind::Percent(0.0, 100.0, 50.0, 0),
        show: Animated,
    },
    Spec {
        id: Octaves,
        en: "Octaves",
        ja: "オクターブ数",
        kind: Kind::Menu(&OCTAVES, &OCTAVES),
        show: Wiggle,
    },
    Spec {
        id: Seed,
        en: "Seed",
        ja: "シード",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec::reset(TimeReset),
    Spec::end(TimeEnd),
    Spec::topic(SlideTopic, "Slide", "スライド"),
    Spec {
        id: Slide,
        en: "Slide",
        ja: "スライド",
        kind: Kind::Switch,
        show: Manual,
    },
    Spec {
        id: SlideAmount,
        en: "Slide Amount",
        ja: "スライドの強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Enabled(Slide),
    },
    Spec {
        id: SlideRate,
        en: "Slide Speed Multiplier",
        ja: "スライドの速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Rate(Slide),
    },
    Spec {
        id: SlideSeed,
        en: "Slide Seed Offset",
        ja: "スライドのシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Rate(Slide),
    },
    Spec {
        id: SlideX,
        en: "Slide X (px)",
        ja: "水平移動 (px)",
        kind: Kind::Number(-2048.0, 2048.0, 36.0, 1),
        show: Enabled(Slide),
    },
    Spec {
        id: SlideY,
        en: "Slide Y (px)",
        ja: "垂直移動 (px)",
        kind: Kind::Number(-2048.0, 2048.0, 22.0, 1),
        show: Enabled(Slide),
    },
    Spec {
        id: SlideDirection,
        en: "Slide Direction (deg)",
        ja: "スライド方向 (度)",
        kind: Kind::Number(-360.0, 360.0, 0.0, 1),
        show: Enabled(Slide),
    },
    Spec {
        id: SlideSpread,
        en: "Slide Angle Spread (deg)",
        ja: "角度分散 (度)",
        kind: Kind::Number(0.0, 180.0, 0.0, 1),
        show: Rate(Slide),
    },
    Spec::reset(SlideReset),
    Spec::end(SlideEnd),
    Spec::topic(RotationTopic, "Rotation", "回転"),
    Spec {
        id: Rotate,
        en: "Rotation",
        ja: "回転",
        kind: Kind::Switch,
        show: Manual,
    },
    Spec {
        id: RotateAmount,
        en: "Rotation Amount",
        ja: "回転の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Enabled(Rotate),
    },
    Spec {
        id: RotateRate,
        en: "Rotation Speed Multiplier",
        ja: "回転の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Rate(Rotate),
    },
    Spec {
        id: RotateSeed,
        en: "Rotation Seed Offset",
        ja: "回転のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Rate(Rotate),
    },
    Spec {
        id: Degrees,
        en: "Rotation (deg)",
        ja: "回転角度 (度)",
        kind: Kind::Number(-360.0, 360.0, 6.0, 1),
        show: Enabled(Rotate),
    },
    Spec {
        id: RotationCenterX,
        en: "Rotation Center X",
        ja: "回転の中心 X",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Enabled(Rotate),
    },
    Spec {
        id: RotationCenterY,
        en: "Rotation Center Y",
        ja: "回転の中心 Y",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Enabled(Rotate),
    },
    Spec::reset(RotationReset),
    Spec::end(RotationEnd),
    Spec::topic(ScaleTopic, "Scale", "拡縮"),
    Spec {
        id: Zoom,
        en: "Scale",
        ja: "拡縮",
        kind: Kind::Switch,
        show: Manual,
    },
    Spec {
        id: ZoomAmount,
        en: "Scale Amount",
        ja: "拡縮の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Enabled(Zoom),
    },
    Spec {
        id: ZoomRate,
        en: "Scale Speed Multiplier",
        ja: "拡縮の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Rate(Zoom),
    },
    Spec {
        id: ZoomSeed,
        en: "Scale Seed Offset",
        ja: "拡縮のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Rate(Zoom),
    },
    Spec {
        id: ZoomSize,
        en: "Scale Increase",
        ja: "拡大率",
        kind: Kind::Percent(0.0, 400.0, 15.0, 1),
        show: Enabled(Zoom),
    },
    Spec {
        id: ZoomShrink,
        en: "Scale Decrease",
        ja: "縮小率",
        kind: Kind::Percent(0.0, 99.0, 0.0, 1),
        show: Enabled(Zoom),
    },
    Spec {
        id: ZoomCenterX,
        en: "Scale Center X",
        ja: "拡縮の中心 X",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Enabled(Zoom),
    },
    Spec {
        id: ZoomCenterY,
        en: "Scale Center Y",
        ja: "拡縮の中心 Y",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Enabled(Zoom),
    },
    Spec::reset(ScaleReset),
    Spec::end(ScaleEnd),
    Spec::topic(RgbTopic, "Chromatic Aberration", "色収差"),
    Spec {
        id: Rgb,
        en: "Chromatic Aberration",
        ja: "色収差",
        kind: Kind::Switch,
        show: Manual,
    },
    Spec {
        id: RgbAmount,
        en: "Aberration Amount",
        ja: "色収差の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Enabled(Rgb),
    },
    Spec {
        id: RgbRate,
        en: "Aberration Speed Multiplier",
        ja: "色収差の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Rate(Rgb),
    },
    Spec {
        id: RgbSeed,
        en: "Aberration Seed Offset",
        ja: "色収差のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Rate(Rgb),
    },
    Spec {
        id: RgbScale,
        en: "Scale RGB",
        ja: "RGB 別拡縮",
        kind: Kind::Switch,
        show: Enabled(Rgb),
    },
    Spec {
        id: RgbCenterX,
        en: "RGB Scale Center X",
        ja: "RGB 拡縮の中心 X",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: RgbField(RgbScale),
    },
    Spec {
        id: RgbCenterY,
        en: "RGB Scale Center Y",
        ja: "RGB 拡縮の中心 Y",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: RgbField(RgbScale),
    },
    Spec {
        id: RedScale,
        en: "Red Scale",
        ja: "赤の倍率",
        kind: Kind::Percent(1.0, 400.0, 103.0, 1),
        show: RgbField(RgbScale),
    },
    Spec {
        id: GreenScale,
        en: "Green Scale",
        ja: "緑の倍率",
        kind: Kind::Percent(1.0, 400.0, 100.0, 1),
        show: RgbField(RgbScale),
    },
    Spec {
        id: BlueScale,
        en: "Blue Scale",
        ja: "青の倍率",
        kind: Kind::Percent(1.0, 400.0, 97.0, 1),
        show: RgbField(RgbScale),
    },
    Spec {
        id: RgbShift,
        en: "Shift RGB",
        ja: "RGB 別移動",
        kind: Kind::Switch,
        show: Enabled(Rgb),
    },
    Spec {
        id: ShiftAngle,
        en: "Shift Angle (deg)",
        ja: "移動方向 (度)",
        kind: Kind::Number(-360.0, 360.0, 0.0, 1),
        show: RgbField(RgbShift),
    },
    Spec {
        id: RedShift,
        en: "Red Shift (px)",
        ja: "赤の移動量 (px)",
        kind: Kind::Number(-512.0, 512.0, -8.0, 1),
        show: RgbField(RgbShift),
    },
    Spec {
        id: GreenShift,
        en: "Green Shift (px)",
        ja: "緑の移動量 (px)",
        kind: Kind::Number(-512.0, 512.0, 0.0, 1),
        show: RgbField(RgbShift),
    },
    Spec {
        id: BlueShift,
        en: "Blue Shift (px)",
        ja: "青の移動量 (px)",
        kind: Kind::Number(-512.0, 512.0, 8.0, 1),
        show: RgbField(RgbShift),
    },
    Spec {
        id: Follow,
        en: "Follow Slide",
        ja: "スライドに追従",
        kind: Kind::Switch,
        show: Enabled(Rgb),
    },
    Spec {
        id: FollowStrength,
        en: "Follow Strength",
        ja: "追従の強さ",
        kind: Kind::Percent(0.0, 100.0, 50.0, 1),
        show: RgbField(Follow),
    },
    Spec::reset(RgbReset),
    Spec::end(RgbEnd),
    Spec::topic(BlurTopic, "Blur", "ぼかし"),
    Spec {
        id: Blur,
        en: "Blur",
        ja: "ぼかし",
        kind: Kind::Switch,
        show: Manual,
    },
    Spec {
        id: BlurAmount,
        en: "Blur Amount",
        ja: "ぼかしの強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Enabled(Blur),
    },
    Spec {
        id: BlurRate,
        en: "Blur Speed Multiplier",
        ja: "ぼかしの速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Rate(Blur),
    },
    Spec {
        id: BlurSeed,
        en: "Blur Seed Offset",
        ja: "ぼかしのシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Rate(Blur),
    },
    Spec {
        id: BlurSize,
        en: "Blur Radius (px)",
        ja: "ぼかし半径 (px)",
        kind: Kind::Number(0.0, 128.0, 6.0, 1),
        show: Enabled(Blur),
    },
    Spec {
        id: BlurDirection,
        en: "Blur Direction (deg)",
        ja: "ぼかし方向 (度)",
        kind: Kind::Number(-360.0, 360.0, 0.0, 1),
        show: Enabled(Blur),
    },
    Spec {
        id: BlurAspect,
        en: "Blur Aspect Ratio",
        ja: "ぼかしの縦横比",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Enabled(Blur),
    },
    Spec::reset(BlurReset),
    Spec::end(BlurEnd),
    Spec::topic(ExposureTopic, "Exposure", "露出"),
    Spec {
        id: Exposure,
        en: "Exposure",
        ja: "露出",
        kind: Kind::Switch,
        show: Manual,
    },
    Spec {
        id: EvAmount,
        en: "Exposure Amount",
        ja: "露出の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Enabled(Exposure),
    },
    Spec {
        id: EvRate,
        en: "Exposure Speed Multiplier",
        ja: "露出の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Rate(Exposure),
    },
    Spec {
        id: EvSeed,
        en: "Exposure Seed Offset",
        ja: "露出のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Rate(Exposure),
    },
    Spec {
        id: Ev,
        en: "Exposure (EV)",
        ja: "露出 (EV)",
        kind: Kind::Number(-5.0, 5.0, 0.5, 2),
        show: Enabled(Exposure),
    },
    Spec {
        id: EvDirection,
        en: "Exposure Direction",
        ja: "明暗方向",
        kind: Kind::Menu(&EV_EN, &EV_JA),
        show: Enabled(Exposure),
    },
    Spec::reset(ExposureReset),
    Spec::end(ExposureEnd),
    Spec::topic(EdgeTopic, "Outside Frame", "画面外の処理"),
    Spec {
        id: Edge,
        en: "Outside Frame",
        ja: "画面外の処理",
        kind: Kind::Menu(&EDGE_EN, &EDGE_JA),
        show: Manual,
    },
    Spec {
        id: SeamBlur,
        en: "Seam Blur (px)",
        ja: "境界ぼかし (px)",
        kind: Kind::Number(0.0, 64.0, 0.0, 1),
        show: Seam,
    },
    Spec {
        id: SeamWidth,
        en: "Seam Width (px)",
        ja: "境界幅 (px)",
        kind: Kind::Number(1.0, 256.0, 12.0, 1),
        show: Seam,
    },
    Spec::reset(EdgeReset),
    Spec::end(EdgeEnd),
];

impl Kind {
    fn limits(self) -> (f64, f64, f64) {
        match self {
            Kind::Menu(en, _) => (1.0, en.len() as f64, if en == OCTAVES { 2.0 } else { 1.0 }),
            Kind::Switch => (0.0, 1.0, 0.0),
            Kind::Number(min, max, default, _)
            | Kind::Percent(min, max, default, _)
            | Kind::Integer(min, max, default) => (min, max, default),
            Kind::GroupStart | Kind::GroupEnd | Kind::Reset => (0.0, 0.0, 0.0),
        }
    }
}

impl Id {
    fn spec(self) -> &'static Spec {
        SPECS
            .iter()
            .find(|spec| spec.id == self)
            .expect("登録済みのパラメーター")
    }

    #[cfg(all(windows, feature = "cuda"))]
    pub(crate) fn parameter_index(self) -> usize {
        SPECS
            .iter()
            .position(|spec| spec.id == self)
            .expect("登録済みのパラメーター")
            + 1
    }
}

pub(crate) fn register(
    params: &mut ae::Parameters<Id>,
    input: ae::InData,
) -> Result<(), ae::Error> {
    // 日本語を表現できない文字コードでは、項目と選択肢をまとめて英語へ戻す。
    let localized = if locale::japanese(input) {
        SPECS
            .iter()
            .map(|spec| {
                let name = if spec.ja.is_empty() {
                    std::ffi::CString::default()
                } else {
                    locale::encode(input, spec.ja)?
                };
                if name.to_bytes_with_nul().len() > 32 {
                    return None;
                }
                let options = if let Kind::Menu(_, ja) = spec.kind {
                    Some(locale::encode(input, &ja.join("|"))?)
                } else {
                    None
                };
                Some((name, options))
            })
            .collect::<Option<Vec<_>>>()
    } else {
        None
    };
    for (index, spec) in SPECS.iter().enumerate() {
        let localized = localized.as_ref().map(|strings| &strings[index]);
        let (min, max, default) = spec.kind.limits();
        let mut flags = match spec.kind {
            Kind::Menu(..) | Kind::Switch | Kind::Reset => {
                ae::ParamFlag::SUPERVISE | ae::ParamFlag::CANNOT_TIME_VARY
            }
            Kind::GroupStart => ae::ParamFlag::START_COLLAPSED,
            _ => ae::ParamFlag::empty(),
        };
        if !matches!(spec.show, Always) {
            flags |= ae::ParamFlag::SKIP_REVEAL_WHEN_UNHIDDEN;
        }
        let invisible = !shown(spec.show, |id| {
            Ok::<_, ae::Error>(id.spec().kind.limits().2)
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
            Kind::GroupStart | Kind::GroupEnd => {
                let group_type = if matches!(spec.kind, Kind::GroupStart) {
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
            Kind::Reset => {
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
            Kind::Switch => {
                let def = ae::CheckBoxDef::setup(|toggle| {
                    toggle.set_default(false);
                    toggle.set_value(false);
                });
                params.add_customized(spec.id, spec.en, def, add)?;
            }
            Kind::Integer(..) => {
                let def = ae::SliderDef::setup(|slider| {
                    slider.set_slider_min(min as i32);
                    slider.set_slider_max(max as i32);
                    slider.set_valid_min(min as i32);
                    slider.set_valid_max(max as i32);
                    slider.set_default(default as i32);
                    slider.set_value(default as i32);
                });
                params.add_customized(spec.id, spec.en, def, add)?;
            }
            Kind::Number(.., precision) | Kind::Percent(.., precision) => {
                let def = ae::FloatSliderDef::setup(|slider| {
                    slider.set_slider_min(min as f32);
                    slider.set_slider_max(max as f32);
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
        Kind::Switch => f64::from(u8::from(param.as_checkbox()?.value())),
        Kind::Integer(..) => f64::from(param.as_slider()?.value()),
        Kind::Number(..) | Kind::Percent(..) => param.as_float_slider()?.value(),
        Kind::GroupStart | Kind::GroupEnd | Kind::Reset => return Err(ae::Error::InvalidParms),
    };
    Ok(checked(id, value))
}

fn checked(id: Id, raw: f64) -> f64 {
    let (min, max, default) = id.spec().kind.limits();
    if raw.is_finite() {
        raw.clamp(min, max)
    } else {
        default
    }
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

pub(crate) fn read<E>(v: impl Fn(Id) -> Result<f64, E>) -> Result<Settings, E> {
    let percent = |id| v(id).map(|value| value as f32 / 100.0);
    let integer = |id| v(id).map(|value| value as i32);
    let f = |id| v(id).map(|value| value as f32);
    let active = |id| v(id).map(|value| value != 0.0);
    let amount = percent(Amount)?;
    if let Some(preset) = preset(integer(Preset)?, amount) {
        return Ok(preset);
    }
    let op = |enable, level, rate, seed| operator(&v, [enable, level, rate, seed]);
    let rgb = SpatialRgb {
        scale: if active(RgbScale)? {
            Some((
                [
                    percent(RedScale)?,
                    percent(GreenScale)?,
                    percent(BlueScale)?,
                ],
                [percent(RgbCenterX)?, percent(RgbCenterY)?],
            ))
        } else {
            None
        },
        shift: if active(RgbShift)? {
            Some((
                [f(RedShift)?, f(GreenShift)?, f(BlueShift)?],
                f(ShiftAngle)?,
            ))
        } else {
            None
        },
        follow: if active(Follow)? {
            Some(percent(FollowStrength)?)
        } else {
            None
        },
    };
    Ok(Settings {
        motion: motion(&v, amount)?,
        slide: slide(&v)?,
        rotation: with_value(
            op(Rotate, RotateAmount, RotateRate, RotateSeed)?,
            Rotation {
                degrees: f(Degrees)?,
                center: [percent(RotationCenterX)?, percent(RotationCenterY)?],
            },
        ),
        scale: with_value(
            op(Zoom, ZoomAmount, ZoomRate, ZoomSeed)?,
            Scale {
                grow: percent(ZoomSize)?,
                shrink: percent(ZoomShrink)?,
                center: [percent(ZoomCenterX)?, percent(ZoomCenterY)?],
            },
        ),
        rgb: with_value(op(Rgb, RgbAmount, RgbRate, RgbSeed)?, rgb),
        blur: with_value(
            op(Blur, BlurAmount, BlurRate, BlurSeed)?,
            BlurShape {
                radius: f(BlurSize)?,
                direction: f(BlurDirection)?,
                aspect: percent(BlurAspect)?,
            },
        ),
        exposure: with_value(
            op(Exposure, EvAmount, EvRate, EvSeed)?,
            ExposureGain {
                ev: f(Ev)?,
                direction: match integer(EvDirection)? {
                    2 => ExposureDirection::Brighten,
                    3 => ExposureDirection::Darken,
                    _ => ExposureDirection::Both,
                },
            },
        ),
        edge: match integer(Edge)? {
            2 => Edge::Repeat,
            3 => Edge::Clamp,
            4 => Edge::Transparent,
            _ => Edge::Unfold,
        },
        seam_blur: f(SeamBlur)?,
        seam_width: f(SeamWidth)?,
    })
}

pub(crate) fn read_slide_sample<E>(
    seconds: f64,
    v: impl Fn(Id) -> Result<f64, E>,
) -> Result<SlideSample, E> {
    let amount = v(Amount)? as f32 / 100.0;
    // スライド追従を有効にできるのは手動設定のときだけ。
    Ok(SlideSample {
        seconds,
        motion: motion(&v, amount)?,
        slide: slide(&v)?,
    })
}

pub(crate) fn follow_sample_ticks(center: i64, scale: u64) -> [i64; 2] {
    let offset = (scale as f64 * FOLLOW_SAMPLE_SECONDS).round().max(1.0) as i64;
    [center.saturating_sub(offset), center.saturating_add(offset)]
}

fn preset(selection: i32, amount: f32) -> Option<Settings> {
    let mut preset = Settings::preset(usize::try_from(selection - 2).ok()?)?;
    preset.motion.amount = amount;
    Some(preset)
}

fn motion<E>(v: &impl Fn(Id) -> Result<f64, E>, amount: f32) -> Result<Motion, E> {
    let percent = |id| v(id).map(|value| value as f32 / 100.0);
    Ok(Motion {
        mode: mode(v(Mode)? as i32),
        amount,
        frequency: v(Frequency)? as f32,
        duration: percent(Duration)?,
        probability: percent(Probability)?,
        attack: percent(Attack)?,
        decay: percent(Decay)?,
        randomness: percent(Randomness)?,
        minimum: percent(Minimum)?,
        sync: percent(Sync)?,
        octaves: v(Octaves)? as u32,
        seed: v(Seed)? as i32,
    })
}

fn slide<E>(v: &impl Fn(Id) -> Result<f64, E>) -> Result<Operator<Translation>, E> {
    Ok(with_value(
        operator(v, [Slide, SlideAmount, SlideRate, SlideSeed])?,
        Translation {
            pixels: [v(SlideX)? as f32, v(SlideY)? as f32],
            direction: v(SlideDirection)? as f32,
            spread: v(SlideSpread)? as f32,
        },
    ))
}

fn operator<E>(
    v: &impl Fn(Id) -> Result<f64, E>,
    [enable, level, rate, seed]: [Id; 4],
) -> Result<Operator<()>, E> {
    Ok(Operator {
        enabled: v(enable)? != 0.0,
        amount: v(level)? as f32 / 100.0,
        rate: v(rate)? as f32,
        seed_offset: v(seed)? as i32,
        value: (),
    })
}

#[cfg(all(test, windows, feature = "cuda"))]
mod tests {
    use super::*;

    #[test]
    fn premiere_gpu_uses_the_host_popup_selection_for_the_drawn_frame() {
        let settings = read(|id| {
            let value = match id {
                Preset => premiere_gpu_value(id, 0.0),
                Mode => premiere_gpu_value(id, 4.0),
                Edge => premiere_gpu_value(id, 3.0),
                Slide => premiere_gpu_value(id, 1.0),
                SlideX => premiere_gpu_value(id, 0.0),
                SlideY => premiere_gpu_value(id, 2.0),
                _ => id.spec().kind.limits().2,
            };
            Ok::<_, std::convert::Infallible>(value)
        })
        .unwrap();
        let bounds = kinejolt_core::Rect {
            left: 0,
            top: 0,
            right: 4,
            bottom: 4,
        };
        let frame = settings.prepare(1.0, bounds, [1.0; 2]);
        let source = |_, y| [y as f32, 0.0, 0.0, 1.0];
        assert_eq!(frame.pixel(1, 1, source), [0.0; 4]);
        assert_eq!(frame.pixel(1, 3, source), [1.0, 0.0, 0.0, 1.0]);
    }
}

fn with_value<T>(op: Operator<()>, value: T) -> Operator<T> {
    Operator {
        enabled: op.enabled,
        amount: op.amount,
        rate: op.rate,
        seed_offset: op.seed_offset,
        value,
    }
}

fn mode(value: i32) -> Mode {
    match value {
        2 => Mode::Burst,
        3 => Mode::Hold,
        4 => Mode::Spike,
        5 => Mode::Static,
        _ => Mode::Wiggle,
    }
}

fn shown<E>(show: Show, v: impl Fn(Id) -> Result<f64, E>) -> Result<bool, E> {
    if matches!(show, Always) {
        return Ok(true);
    }
    if v(Preset)? != 1.0 {
        return Ok(false);
    }
    let mode = mode(v(Mode)? as i32);
    Ok(match show {
        Always | Manual => true,
        Animated => mode != Mode::Static,
        Wiggle => mode == Mode::Wiggle,
        Events => matches!(mode, Mode::Burst | Mode::Hold | Mode::Spike),
        Impulses => matches!(mode, Mode::Burst | Mode::Spike),
        Enabled(switch) => v(switch)? != 0.0,
        Rate(switch) => mode != Mode::Static && v(switch)? != 0.0,
        RgbField(switch) => v(Rgb)? != 0.0 && v(switch)? != 0.0,
        Seam => v(Edge)? <= 2.0,
    })
}

fn reset_fields(parameter_index: usize) -> Option<&'static [Spec]> {
    let index = parameter_index.checked_sub(1)?;
    if !matches!(SPECS.get(index)?.kind, Kind::Reset) {
        return None;
    }
    let before = &SPECS[..index];
    let start = before
        .iter()
        .rposition(|spec| matches!(spec.kind, Kind::GroupStart))?;
    Some(&before[start + 1..])
}

#[cfg(test)]
#[test]
fn slide_reset_updates_only_the_current_values_in_its_group() {
    use std::collections::HashMap;

    let mut raw = vec![unsafe { std::mem::zeroed::<ae::sys::PF_ParamDef>() }; SPECS.len() + 1];
    let mut map = HashMap::new();
    let mut reset_index = 0;
    for (i, spec) in SPECS.iter().enumerate() {
        let index = i + 1;
        if spec.id == SlideReset {
            reset_index = index;
        }
        let type_ = match spec.kind {
            Kind::Menu(..) => {
                raw[index].u.pd.value = 1;
                ae::ParamType::PopUp
            }
            Kind::Switch => {
                raw[index].u.bd.value = 1;
                ae::ParamType::CheckBox
            }
            Kind::Integer(..) => {
                raw[index].u.sd.value = 42;
                ae::ParamType::Slider
            }
            Kind::Number(..) | Kind::Percent(..) => {
                raw[index].u.fs_d.value = 42.0;
                ae::ParamType::FloatSlider
            }
            _ => continue,
        };
        raw[index].param_type = type_.into();
        map.insert(spec.id, ae::ParamMapInfo { index, type_ });
    }
    let ptrs: Vec<_> = raw.iter_mut().map(std::ptr::from_mut).collect();
    let input = unsafe { std::mem::zeroed::<ae::sys::PF_InData>() };
    let mut params = ae::Parameters::with_params(&input, &ptrs, Some(&map), ptrs.len());
    reset(&mut params, reset_index).unwrap();

    for (id, default) in [
        (Slide, 0.0),
        (SlideAmount, 100.0),
        (SlideRate, 1.0),
        (SlideSeed, 0.0),
        (SlideX, 36.0),
        (SlideY, 22.0),
        (SlideDirection, 0.0),
        (SlideSpread, 0.0),
    ] {
        assert_eq!(ae_value(&params, id).unwrap(), default);
        let flags = unsafe { params.get(id).unwrap().as_ref().uu.change_flags };
        assert_eq!(flags, ae::ChangeFlag::CHANGED_VALUE.bits());
    }
    for (id, value) in [(Preset, 1.0), (Amount, 42.0), (Degrees, 42.0)] {
        assert_eq!(ae_value(&params, id).unwrap(), value);
        let flags = unsafe { params.get(id).unwrap().as_ref().uu.change_flags };
        assert_eq!(flags, 0);
    }
}

pub(crate) fn reset(
    params: &mut ae::Parameters<Id>,
    parameter_index: usize,
) -> Result<(), ae::Error> {
    let Some(fields) = reset_fields(parameter_index) else {
        return Ok(());
    };
    if ae_value(params, Preset)? != 1.0 {
        return Ok(());
    }
    for spec in fields {
        let mut param = params.get_mut(spec.id)?;
        let (_, _, default) = spec.kind.limits();
        match spec.kind {
            Kind::Menu(..) => {
                param.as_popup_mut()?.set_value(default as i32);
            }
            Kind::Switch => {
                param.as_checkbox_mut()?.set_value(default != 0.0);
            }
            Kind::Integer(..) => {
                param.as_slider_mut()?.set_value(default as i32);
            }
            Kind::Number(..) | Kind::Percent(..) => {
                param.as_float_slider_mut()?.set_value(default);
            }
            Kind::GroupStart | Kind::GroupEnd | Kind::Reset => unreachable!(),
        }
        // ホストに現在時刻の値だけを反映させ、他時刻のキーや式には触れない。
        param.set_value_changed();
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
            let hidden = !shown(spec.show, |id| ae_value(params, id))?;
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
