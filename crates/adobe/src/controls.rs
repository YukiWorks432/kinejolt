use crate::{ae, locale};
use kinejolt_core::{
    BeatTiming, Blur as BlurShape, Edge, Exposure as ExposureGain, ExposureDirection,
    FOLLOW_SAMPLE_SECONDS, Mode, Motion, Operator, Rect, RenderPlan, Rotation, Scale, Settings,
    Shutter, Slide as Translation, SlideDistance, SlideSample, SpatialRgb, TransformSample,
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
    LegacyOctaves = 1011,
    Seed = 1012,
    SlideAmount = 1014,
    SlideRate = 1015,
    SlideSeed = 1016,
    SlideX = 1017,
    SlideY = 1018,
    RotateAmount = 1020,
    RotateRate = 1021,
    RotateSeed = 1022,
    Degrees = 1023,
    ZoomAmount = 1025,
    ZoomRate = 1026,
    ZoomSeed = 1027,
    ZoomSize = 1028,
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
    FollowStrength = 1045,
    BlurAmount = 1047,
    BlurRate = 1048,
    BlurSeed = 1049,
    BlurSize = 1050,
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
    RgbScaleEnd = 1093,
    RgbShiftEnd = 1094,
    Octaves = 1095,
    SlideUnit = 1096,
    SlidePercentX = 1097,
    SlidePercentY = 1098,
    TimeGraph = 1099,
    MotionBlurTopic = 1100,
    ShutterAngle = 1101,
    ShutterPhase = 1102,
    ShutterSamples = 1103,
    MotionBlurReset = 1104,
    MotionBlurEnd = 1105,
    SpeedUnit = 1106,
    Tempo = 1107,
    BeatInterval = 1108,
    BeatOrigin = 1109,
    SetBeatOrigin = 1110,
    SharedEventStart = 1111,
}
use Id::*;

#[derive(Clone, Copy)]
enum Kind {
    Menu(&'static [&'static str], &'static [&'static str]),
    Number(f64, f64, f64, i16),
    Percent(f64, f64, f64, i16),
    Integer(f64, f64, f64),
    GroupStart { collapsed: bool },
    GroupEnd,
    Button,
    Graph,
}

#[derive(Clone, Copy)]
enum Show {
    Always,
    Animated,
    Hertz,
    Beats,
    BeatEvents,
    Wiggle,
    Events,
    Impulses,
    Seam,
    SlidePixels,
    SlidePercent,
    Never,
}
use Show::{Always, Animated, Events, Impulses, Never, Seam, SlidePercent, SlidePixels, Wiggle};

#[derive(Clone, Copy)]
struct Spec {
    id: Id,
    en: &'static str,
    ja: &'static str,
    kind: Kind,
    show: Show,
}

impl Spec {
    fn valid_range(self) -> (f64, f64) {
        match self.id {
            Amount | SlideAmount | RotateAmount | ZoomAmount | RgbAmount | BlurAmount
            | EvAmount => (0.0, 200.0),
            Frequency => (0.05, 60.0),
            Tempo => (20.0, 400.0),
            BeatOrigin => (-86_400.0, 86_400.0),
            Octaves => (0.0, 4.0),
            Duration => (1.0, 100.0),
            SlideRate | RotateRate | ZoomRate | RgbRate | BlurRate | EvRate => (0.01, 32.0),
            Seed | SlideSeed | RotateSeed | ZoomSeed | RgbSeed | BlurSeed | EvSeed => {
                (-16_000_000.0, 16_000_000.0)
            }
            SlideX | SlideY => (-8192.0, 8192.0),
            SlidePercentX | SlidePercentY => (-100.0, 100.0),
            Degrees => (-2880.0, 2880.0),
            SlideSpread => (0.0, 360.0),
            RotationCenterX | RotationCenterY | ZoomCenterX | ZoomCenterY | RgbCenterX
            | RgbCenterY => (-200.0, 300.0),
            ZoomSize | RedScale | GreenScale | BlueScale => (self.kind.limits().0, 1600.0),
            RedShift | GreenShift | BlueShift => (-4096.0, 4096.0),
            FollowStrength => (0.0, 400.0),
            BlurSize => (0.0, 256.0),
            Ev => (-12.0, 12.0),
            SeamBlur => (0.0, 512.0),
            SeamWidth => (1.0, 2048.0),
            _ => {
                let (min, max, _) = self.kind.limits();
                (min, max)
            }
        }
    }

    // グループをリセットしたときは時間変調を止め、効果ごとの値は維持する。
    fn reset_value(self) -> f64 {
        match self.id {
            Mode => 5.0,
            BeatInterval => 6.0,
            _ => self.kind.limits().2,
        }
    }

    // 新規適用時の暫定値。使用感の調整はここで行い、リセット時の値と分ける。
    fn initial_value(self) -> f64 {
        if self.id == Mode {
            1.0
        } else {
            self.reset_value()
        }
    }

    const fn topic(id: Id, en: &'static str, ja: &'static str) -> Self {
        Self {
            id,
            en,
            ja,
            kind: Kind::GroupStart { collapsed: true },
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
            kind: Kind::Button,
            show: Always,
        }
    }
}

const BPM_UNIT: f64 = 2.0;
const BEAT_INTERVALS: [(u8, u8); 10] = [
    (1, 8),
    (1, 4),
    (1, 3),
    (1, 2),
    (2, 3),
    (1, 1),
    (3, 2),
    (2, 1),
    (3, 1),
    (4, 1),
];
const BEAT_INTERVAL_EN: [&str; 10] = [
    "1/8 beat",
    "1/4 beat",
    "1/3 beat",
    "1/2 beat",
    "2/3 beat",
    "1 beat",
    "1.5 beats",
    "2 beats",
    "3 beats",
    "4 beats",
];
const BEAT_INTERVAL_JA: [&str; 10] = [
    "1/8 拍", "1/4 拍", "1/3 拍", "1/2 拍", "2/3 拍", "1 拍", "1.5 拍", "2 拍", "3 拍", "4 拍",
];
const MODE_EN: [&str; 5] = ["Wiggle", "Burst", "Hold", "Spike", "Static"];
const MODE_JA: [&str; 5] = ["ウィグル", "バースト", "保持", "スパイク", "静止"];
const EDGE_EN: [&str; 4] = ["Unfold", "Repeat", "Clamp", "Transparent"];
const EDGE_JA: [&str; 4] = ["鏡面反復", "反復", "端を延長", "透明"];
const EV_EN: [&str; 3] = ["Both", "Brighten", "Darken"];
const EV_JA: [&str; 3] = ["明暗両方", "明るく", "暗く"];
const OCTAVES: [&str; 4] = ["1", "2", "3", "4"];
const PRESET_EN: [&str; 9] = [
    "Choose a preset",
    "Handheld",
    "Punch",
    "Bass Hit",
    "RGB Glitch",
    "Film Jitter",
    "Earthquake",
    "Chromatic Lens",
    "Strobe",
];
const PRESET_JA: [&str; 9] = [
    "プリセットを選択",
    "手持ち",
    "パンチ",
    "ベースヒット",
    "RGB グリッチ",
    "フィルムの揺れ",
    "地震",
    "レンズの色収差",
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
        show: Always,
    },
    Spec {
        id: SpeedUnit,
        en: "Speed Unit",
        ja: "速度指定",
        kind: Kind::Menu(&["Hz", "BPM / Beats"], &["Hz", "BPM・拍"]),
        show: Animated,
    },
    Spec {
        id: Frequency,
        en: "Speed (Hz)",
        ja: "速度 (Hz)",
        kind: Kind::Number(0.5, 8.0, 3.0, 2),
        show: Show::Hertz,
    },
    Spec {
        id: Tempo,
        en: "BPM",
        ja: "BPM",
        kind: Kind::Number(40.0, 240.0, 120.0, 2),
        show: Show::Beats,
    },
    Spec {
        id: BeatInterval,
        en: "Beat Interval",
        ja: "拍間隔",
        kind: Kind::Menu(&BEAT_INTERVAL_EN, &BEAT_INTERVAL_JA),
        show: Show::Beats,
    },
    Spec {
        id: BeatOrigin,
        en: "Beat Origin (s)",
        ja: "基準拍 (秒)",
        kind: Kind::Number(-2.0, 2.0, 0.0, 3),
        show: Show::Beats,
    },
    Spec {
        id: SetBeatOrigin,
        en: "Set Beat Origin Here",
        ja: "ここを基準拍に",
        kind: Kind::Button,
        show: Show::Beats,
    },
    Spec {
        id: SharedEventStart,
        en: "Shared Event Start",
        ja: "共通イベントの開始",
        kind: Kind::Menu(
            &["On Beat", "Random Delay"],
            &["拍に合わせる", "ばらつきあり"],
        ),
        show: Show::BeatEvents,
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
        id: LegacyOctaves,
        en: "Legacy Octaves",
        ja: "旧オクターブ数",
        kind: Kind::Menu(&OCTAVES, &OCTAVES),
        show: Never,
    },
    Spec {
        id: Octaves,
        en: "Octaves",
        ja: "オクターブ数",
        kind: Kind::Integer(1.0, 4.0, 2.0),
        show: Wiggle,
    },
    Spec {
        id: Seed,
        en: "Seed",
        ja: "シード",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec {
        id: TimeGraph,
        en: "Time Graph",
        ja: "時間グラフ",
        kind: Kind::Graph,
        show: Always,
    },
    Spec::reset(TimeReset),
    Spec::end(TimeEnd),
    Spec::topic(SlideTopic, "Slide", "スライド"),
    Spec {
        id: SlideAmount,
        en: "Slide Amount",
        ja: "スライドの強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: SlideRate,
        en: "Slide Speed Multiplier",
        ja: "スライドの速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Animated,
    },
    Spec {
        id: SlideSeed,
        en: "Slide Seed Offset",
        ja: "スライドのシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec {
        id: SlideUnit,
        en: "Slide Unit",
        ja: "スライドの単位",
        kind: Kind::Menu(&["px", "%"], &["px", "%"]),
        show: Always,
    },
    Spec {
        id: SlideX,
        en: "Slide X (px)",
        ja: "水平移動 (px)",
        kind: Kind::Number(-2048.0, 2048.0, 0.0, 1),
        show: SlidePixels,
    },
    Spec {
        id: SlideY,
        en: "Slide Y (px)",
        ja: "垂直移動 (px)",
        kind: Kind::Number(-2048.0, 2048.0, 0.0, 1),
        show: SlidePixels,
    },
    Spec {
        id: SlidePercentX,
        en: "Slide X",
        ja: "水平移動",
        kind: Kind::Percent(-25.0, 25.0, 0.0, 2),
        show: SlidePercent,
    },
    Spec {
        id: SlidePercentY,
        en: "Slide Y",
        ja: "垂直移動",
        kind: Kind::Percent(-25.0, 25.0, 0.0, 2),
        show: SlidePercent,
    },
    Spec {
        id: SlideDirection,
        en: "Slide Direction (deg)",
        ja: "スライド方向 (度)",
        kind: Kind::Number(-360.0, 360.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: SlideSpread,
        en: "Slide Angle Spread (deg)",
        ja: "角度分散 (度)",
        kind: Kind::Number(0.0, 180.0, 0.0, 1),
        show: Animated,
    },
    Spec::reset(SlideReset),
    Spec::end(SlideEnd),
    Spec::topic(RotationTopic, "Rotation", "回転"),
    Spec {
        id: RotateAmount,
        en: "Rotation Amount",
        ja: "回転の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: RotateRate,
        en: "Rotation Speed Multiplier",
        ja: "回転の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Animated,
    },
    Spec {
        id: RotateSeed,
        en: "Rotation Seed Offset",
        ja: "回転のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec {
        id: Degrees,
        en: "Rotation (deg)",
        ja: "回転角度 (度)",
        kind: Kind::Number(-360.0, 360.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: RotationCenterX,
        en: "Rotation Center X",
        ja: "回転の中心 X",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Always,
    },
    Spec {
        id: RotationCenterY,
        en: "Rotation Center Y",
        ja: "回転の中心 Y",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Always,
    },
    Spec::reset(RotationReset),
    Spec::end(RotationEnd),
    Spec::topic(ScaleTopic, "Scale", "拡縮"),
    Spec {
        id: ZoomAmount,
        en: "Scale Amount",
        ja: "拡縮の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: ZoomRate,
        en: "Scale Speed Multiplier",
        ja: "拡縮の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Animated,
    },
    Spec {
        id: ZoomSeed,
        en: "Scale Seed Offset",
        ja: "拡縮のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec {
        id: ZoomSize,
        en: "Scale Increase",
        ja: "拡大率",
        kind: Kind::Percent(0.0, 400.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: ZoomShrink,
        en: "Scale Decrease",
        ja: "縮小率",
        kind: Kind::Percent(0.0, 99.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: ZoomCenterX,
        en: "Scale Center X",
        ja: "拡縮の中心 X",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Always,
    },
    Spec {
        id: ZoomCenterY,
        en: "Scale Center Y",
        ja: "拡縮の中心 Y",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Always,
    },
    Spec::reset(ScaleReset),
    Spec::end(ScaleEnd),
    Spec::topic(RgbTopic, "Chromatic Aberration", "色収差"),
    Spec {
        id: RgbAmount,
        en: "Aberration Amount",
        ja: "色収差の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: RgbRate,
        en: "Aberration Speed Multiplier",
        ja: "色収差の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Animated,
    },
    Spec {
        id: RgbSeed,
        en: "Aberration Seed Offset",
        ja: "色収差のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec {
        id: RgbScale,
        en: "Scale RGB",
        ja: "RGB 別拡縮",
        kind: Kind::GroupStart { collapsed: false },
        show: Always,
    },
    Spec {
        id: RgbCenterX,
        en: "RGB Scale Center X",
        ja: "RGB 拡縮の中心 X",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Always,
    },
    Spec {
        id: RgbCenterY,
        en: "RGB Scale Center Y",
        ja: "RGB 拡縮の中心 Y",
        kind: Kind::Percent(-100.0, 200.0, 50.0, 1),
        show: Always,
    },
    Spec {
        id: RedScale,
        en: "Red Scale",
        ja: "赤の倍率",
        kind: Kind::Percent(1.0, 400.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: GreenScale,
        en: "Green Scale",
        ja: "緑の倍率",
        kind: Kind::Percent(1.0, 400.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: BlueScale,
        en: "Blue Scale",
        ja: "青の倍率",
        kind: Kind::Percent(1.0, 400.0, 100.0, 1),
        show: Always,
    },
    Spec::end(RgbScaleEnd),
    Spec {
        id: RgbShift,
        en: "Shift RGB",
        ja: "RGB 別移動",
        kind: Kind::GroupStart { collapsed: false },
        show: Always,
    },
    Spec {
        id: ShiftAngle,
        en: "Shift Angle (deg)",
        ja: "移動方向 (度)",
        kind: Kind::Number(-360.0, 360.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: RedShift,
        en: "Red Shift (px)",
        ja: "赤の移動量 (px)",
        kind: Kind::Number(-512.0, 512.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: GreenShift,
        en: "Green Shift (px)",
        ja: "緑の移動量 (px)",
        kind: Kind::Number(-512.0, 512.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: BlueShift,
        en: "Blue Shift (px)",
        ja: "青の移動量 (px)",
        kind: Kind::Number(-512.0, 512.0, 0.0, 1),
        show: Always,
    },
    Spec::end(RgbShiftEnd),
    Spec {
        id: FollowStrength,
        en: "Follow Slide",
        ja: "スライドに追従",
        kind: Kind::Percent(0.0, 100.0, 0.0, 1),
        show: Always,
    },
    Spec::reset(RgbReset),
    Spec::end(RgbEnd),
    Spec::topic(BlurTopic, "Blur", "ぼかし"),
    Spec {
        id: BlurAmount,
        en: "Blur Amount",
        ja: "ぼかしの強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: BlurRate,
        en: "Blur Speed Multiplier",
        ja: "ぼかしの速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Animated,
    },
    Spec {
        id: BlurSeed,
        en: "Blur Seed Offset",
        ja: "ぼかしのシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec {
        id: BlurSize,
        en: "Blur Radius (px)",
        ja: "ぼかし半径 (px)",
        kind: Kind::Number(0.0, 128.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: BlurDirection,
        en: "Blur Direction (deg)",
        ja: "ぼかし方向 (度)",
        kind: Kind::Number(-360.0, 360.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: BlurAspect,
        en: "Blur Aspect Ratio",
        ja: "ぼかしの縦横比",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec::reset(BlurReset),
    Spec::end(BlurEnd),
    Spec::topic(ExposureTopic, "Exposure", "露出"),
    Spec {
        id: EvAmount,
        en: "Exposure Amount",
        ja: "露出の強さ",
        kind: Kind::Percent(0.0, 100.0, 100.0, 1),
        show: Always,
    },
    Spec {
        id: EvRate,
        en: "Exposure Speed Multiplier",
        ja: "露出の速度倍率",
        kind: Kind::Number(0.1, 8.0, 1.0, 2),
        show: Animated,
    },
    Spec {
        id: EvSeed,
        en: "Exposure Seed Offset",
        ja: "露出のシード差",
        kind: Kind::Integer(-1000000.0, 1000000.0, 0.0),
        show: Animated,
    },
    Spec {
        id: Ev,
        en: "Exposure (EV)",
        ja: "露出 (EV)",
        kind: Kind::Number(-5.0, 5.0, 0.0, 2),
        show: Always,
    },
    Spec {
        id: EvDirection,
        en: "Exposure Direction",
        ja: "明暗方向",
        kind: Kind::Menu(&EV_EN, &EV_JA),
        show: Always,
    },
    Spec::reset(ExposureReset),
    Spec::end(ExposureEnd),
    Spec::topic(EdgeTopic, "Outside Frame", "画面外の処理"),
    Spec {
        id: Edge,
        en: "Outside Frame",
        ja: "画面外の処理",
        kind: Kind::Menu(&EDGE_EN, &EDGE_JA),
        show: Always,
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
    Spec::topic(MotionBlurTopic, "Motion Blur", "モーションブラー"),
    Spec {
        id: ShutterAngle,
        en: "Shutter Angle (deg)",
        ja: "シャッター角 (deg)",
        kind: Kind::Number(0.0, 720.0, 0.0, 1),
        show: Always,
    },
    Spec {
        id: ShutterPhase,
        en: "Shutter Phase (deg)",
        ja: "シャッター位相 (deg)",
        kind: Kind::Number(-360.0, 360.0, -90.0, 1),
        show: Always,
    },
    Spec {
        id: ShutterSamples,
        en: "Samples",
        ja: "サンプル数",
        kind: Kind::Integer(2.0, Shutter::MAX_SAMPLES as f64, 8.0),
        show: Always,
    },
    Spec::reset(MotionBlurReset),
    Spec::end(MotionBlurEnd),
];

impl Kind {
    fn limits(self) -> (f64, f64, f64) {
        match self {
            Kind::Menu(en, _) => (1.0, en.len() as f64, if en == OCTAVES { 2.0 } else { 1.0 }),
            Kind::Number(min, max, default, _)
            | Kind::Percent(min, max, default, _)
            | Kind::Integer(min, max, default) => (min, max, default),
            Kind::GroupStart { .. } | Kind::GroupEnd | Kind::Button | Kind::Graph => {
                (0.0, 0.0, 0.0)
            }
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

    #[cfg(any(test, all(windows, feature = "cuda")))]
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
                let options = if let Kind::Menu(_, ja) = spec.kind {
                    Some(encode(&ja.join("|"))?)
                } else {
                    None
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
            Kind::Menu(..) | Kind::Button => {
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
                    | BeatInterval
                    | BeatOrigin
                    | SharedEventStart
                    | Duration
                    | Probability
                    | Attack
                    | Decay
                    | Randomness
                    | Minimum
                    | Sync
                    | Octaves
                    | Seed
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
            SpeedUnit | Tempo | BeatInterval | BeatOrigin | SharedEventStart
        ) {
            flags |= ae::ParamFlag::USE_VALUE_FOR_OLD_PROJECTS;
        }
        let invisible = !shown(spec.show, |id| {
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
        Kind::Integer(..) => f64::from(param.as_slider()?.value()),
        Kind::Number(..) | Kind::Percent(..) => param.as_float_slider()?.value(),
        Kind::GroupStart { .. } | Kind::GroupEnd | Kind::Button | Kind::Graph => {
            return Err(ae::Error::InvalidParms);
        }
    };
    Ok(checked(id, value))
}

fn checked(id: Id, raw: f64) -> f64 {
    let spec = id.spec();
    let (min, max) = spec.valid_range();
    if raw.is_finite() {
        raw.clamp(min, max)
    } else {
        spec.initial_value()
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
    let amount = percent(Amount)?;
    let rgb = SpatialRgb {
        scale: [
            percent(RedScale)?,
            percent(GreenScale)?,
            percent(BlueScale)?,
        ],
        center: [percent(RgbCenterX)?, percent(RgbCenterY)?],
        shift: [f(RedShift)?, f(GreenShift)?, f(BlueShift)?],
        direction: f(ShiftAngle)?,
        follow: percent(FollowStrength)?,
    };
    Ok(Settings {
        motion: motion(&v, amount)?,
        slide: slide(&v)?,
        rotation: rotation(&v)?,
        scale: scale(&v)?,
        rgb: operator(&v, [RgbAmount, RgbRate, RgbSeed], rgb)?,
        blur: operator(
            &v,
            [BlurAmount, BlurRate, BlurSeed],
            BlurShape {
                radius: f(BlurSize)?,
                direction: f(BlurDirection)?,
                aspect: percent(BlurAspect)?,
            },
        )?,
        exposure: operator(
            &v,
            [EvAmount, EvRate, EvSeed],
            ExposureGain {
                ev: f(Ev)?,
                direction: match integer(EvDirection)? {
                    2 => ExposureDirection::Brighten,
                    3 => ExposureDirection::Darken,
                    _ => ExposureDirection::Both,
                },
            },
        )?,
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

pub(crate) struct SampledFrame {
    pub settings: Settings,
    pub seconds: f64,
    pub follow: Option<[SlideSample; 2]>,
    pub shutter: Vec<TransformSample>,
}

impl SampledFrame {
    pub fn prepare(&self, bounds: Rect, source_size: [f32; 2], preview: [f32; 2]) -> RenderPlan {
        self.settings.prepare_frame(
            self.seconds,
            bounds,
            source_size,
            preview,
            self.follow,
            &self.shutter,
        )
    }
}

pub(crate) fn shutter_samples<E>(
    settings: &Settings,
    frame_step: f64,
    current: impl Fn(Id) -> Result<f64, E>,
    sample: impl FnMut(f64) -> Result<TransformSample, E>,
) -> Result<Vec<TransformSample>, E> {
    if settings.motion.amount == 0.0 || frame_step == 0.0 {
        return Ok(Vec::new());
    }
    let angle = current(ShutterAngle)?;
    if angle == 0.0 {
        return Ok(Vec::new());
    }
    let shutter = Shutter {
        angle,
        phase: current(ShutterPhase)?,
        samples: current(ShutterSamples)? as u32,
    };
    shutter.offsets(frame_step).map(sample).collect()
}

pub(crate) fn read_transform_sample<E>(
    seconds: f64,
    v: impl Fn(Id) -> Result<f64, E>,
) -> Result<TransformSample, E> {
    Ok(TransformSample {
        seconds,
        motion: motion(&v, v(Amount)? as f32 / 100.0)?,
        slide: slide(&v)?,
        rotation: rotation(&v)?,
        scale: scale(&v)?,
    })
}

fn rotation<E>(v: &impl Fn(Id) -> Result<f64, E>) -> Result<Operator<Rotation>, E> {
    operator(
        v,
        [RotateAmount, RotateRate, RotateSeed],
        Rotation {
            degrees: v(Degrees)? as f32,
            center: [
                v(RotationCenterX)? as f32 / 100.0,
                v(RotationCenterY)? as f32 / 100.0,
            ],
        },
    )
}

fn scale<E>(v: &impl Fn(Id) -> Result<f64, E>) -> Result<Operator<Scale>, E> {
    operator(
        v,
        [ZoomAmount, ZoomRate, ZoomSeed],
        Scale {
            grow: v(ZoomSize)? as f32 / 100.0,
            shrink: v(ZoomShrink)? as f32 / 100.0,
            center: [
                v(ZoomCenterX)? as f32 / 100.0,
                v(ZoomCenterY)? as f32 / 100.0,
            ],
        },
    )
}

pub(crate) fn read_slide_sample<E>(
    seconds: f64,
    v: impl Fn(Id) -> Result<f64, E>,
) -> Result<SlideSample, E> {
    let amount = v(Amount)? as f32 / 100.0;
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

fn motion<E>(v: &impl Fn(Id) -> Result<f64, E>, amount: f32) -> Result<Motion, E> {
    let percent = |id| v(id).map(|value| value as f32 / 100.0);
    let octaves = match v(Octaves)? as u32 {
        0 => v(LegacyOctaves)? as u32,
        value => value,
    };
    let (frequency, beat) = if v(SpeedUnit)? == BPM_UNIT {
        let index = v(BeatInterval)? as usize - 1;
        let (numerator, denominator) = BEAT_INTERVALS[index];
        (
            v(Tempo)? * f64::from(denominator) / (60.0 * f64::from(numerator)),
            Some(BeatTiming {
                origin_seconds: v(BeatOrigin)?,
                on_beat: v(SharedEventStart)? == 1.0,
            }),
        )
    } else {
        // 既存の Hz プロジェクトと同じ精度で位相を求める。
        (f64::from(v(Frequency)? as f32), None)
    };
    Ok(Motion {
        mode: mode(v(Mode)? as i32),
        amount,
        frequency,
        beat,
        duration: percent(Duration)?,
        probability: percent(Probability)?,
        attack: percent(Attack)?,
        decay: percent(Decay)?,
        randomness: percent(Randomness)?,
        minimum: percent(Minimum)?,
        sync: percent(Sync)?,
        octaves,
        seed: v(Seed)? as i32,
    })
}

const PERCENT_SLIDE_UNIT: f64 = 2.0;

fn slide<E>(v: &impl Fn(Id) -> Result<f64, E>) -> Result<Operator<Translation>, E> {
    operator(
        v,
        [SlideAmount, SlideRate, SlideSeed],
        Translation {
            distance: if v(SlideUnit)? == PERCENT_SLIDE_UNIT {
                SlideDistance::Fraction([
                    v(SlidePercentX)? as f32 / 100.0,
                    v(SlidePercentY)? as f32 / 100.0,
                ])
            } else {
                SlideDistance::Pixels([v(SlideX)? as f32, v(SlideY)? as f32])
            },
            direction: v(SlideDirection)? as f32,
            spread: v(SlideSpread)? as f32,
        },
    )
}

fn operator<T, E>(
    v: &impl Fn(Id) -> Result<f64, E>,
    [level, rate, seed]: [Id; 3],
    value: T,
) -> Result<Operator<T>, E> {
    Ok(Operator {
        amount: v(level)? as f32 / 100.0,
        rate: v(rate)? as f32,
        seed_offset: v(seed)? as i32,
        value,
    })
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
    let time_mode = || v(Mode).map(|value| mode(value as i32));
    let events = || time_mode().map(|mode| matches!(mode, Mode::Burst | Mode::Hold | Mode::Spike));
    Ok(match show {
        Always => true,
        Never => false,
        Seam => v(Edge)? <= 2.0,
        SlidePixels => v(SlideUnit)? != PERCENT_SLIDE_UNIT,
        SlidePercent => v(SlideUnit)? == PERCENT_SLIDE_UNIT,
        Animated => time_mode()? != Mode::Static,
        Show::Hertz => time_mode()? != Mode::Static && v(SpeedUnit)? != BPM_UNIT,
        Show::Beats => time_mode()? != Mode::Static && v(SpeedUnit)? == BPM_UNIT,
        Show::BeatEvents => events()? && v(SpeedUnit)? == BPM_UNIT,
        Wiggle => time_mode()? == Mode::Wiggle,
        Events => events()?,
        Impulses => matches!(time_mode()?, Mode::Burst | Mode::Spike),
    })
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

// 選択肢はパラメーターと同じ単位で記述する。省略した項目は中立値に戻す。
fn preset_values(selection: i32) -> Option<&'static [(Id, f64)]> {
    Some(match selection {
        2 => &[
            (Mode, 1.0),
            (Frequency, 0.5),
            (Octaves, 4.0),
            (Randomness, 0.0),
            (Minimum, 0.0),
            (SlideUnit, PERCENT_SLIDE_UNIT),
            (SlidePercentX, 5.0),
            (SlidePercentY, 5.0),
            (Degrees, 1.5),
            (ZoomSize, 1.0),
            (ZoomShrink, 1.0),
            (ShutterSamples, 32.0),
        ],
        3 => &[
            (Mode, 2.0),
            (Frequency, 2.2),
            (Duration, 38.0),
            (Attack, 6.0),
            (Decay, 86.0),
            (Randomness, 28.0),
            (Minimum, 65.0),
            (Sync, 100.0),
            (SlideUnit, PERCENT_SLIDE_UNIT),
            (SlidePercentX, 50.0),
            (SlidePercentY, 50.0),
            (Degrees, 5.0),
            (ZoomSize, 105.0),
            (ZoomShrink, 25.0),
            (BlurSize, 7.0),
            (BlurAspect, 65.0),
        ],
        4 => &[
            (Mode, 4.0),
            (Frequency, 1.8),
            (Duration, 66.0),
            (Attack, 0.0),
            (Decay, 72.0),
            (Randomness, 24.0),
            (Minimum, 70.0),
            (Sync, 100.0),
            (ZoomSize, 120.0),
            (RedScale, 107.0),
            (BlueScale, 94.0),
        ],
        5 => &[
            (Mode, 1.0),
            (Frequency, 7.5),
            (Duration, 28.0),
            (Probability, 70.0),
            (Octaves, 3.0),
            (Randomness, 100.0),
            (Minimum, 100.0),
            (Sync, 100.0),
            (SlideUnit, PERCENT_SLIDE_UNIT),
            (SlidePercentX, 50.0),
            (SlidePercentY, 50.0),
            (ZoomSize, 100.0),
            (RedShift, -72.0),
            (BlueShift, 72.0),
            (BlurAspect, 0.0),
            (Ev, 0.5),
            (ShutterAngle, 45.0),
            (ShutterSamples, 32.0),
        ],
        6 => &[
            (Mode, 3.0),
            (Frequency, 12.0),
            (Duration, 100.0),
            (Sync, 100.0),
            (SlideUnit, PERCENT_SLIDE_UNIT),
            (SlidePercentX, 0.45),
            (SlidePercentY, 1.1),
            (Degrees, 0.4),
        ],
        7 => &[
            (Mode, 1.0),
            (Frequency, 9.5),
            (Octaves, 3.0),
            (Randomness, 50.0),
            (Minimum, 30.0),
            (Sync, 65.0),
            (SlideUnit, PERCENT_SLIDE_UNIT),
            (SlidePercentX, 22.0),
            (SlidePercentY, 15.0),
            (Degrees, 8.0),
        ],
        8 => &[(RedScale, 104.0), (BlueScale, 96.0)],
        9 => &[
            (Mode, 4.0),
            (Frequency, 6.0),
            (Duration, 60.0),
            (Probability, 65.0),
            (Attack, 0.0),
            (Decay, 50.0),
            (Randomness, 35.0),
            (Minimum, 75.0),
            (Ev, 1.6),
        ],
        _ => return None,
    })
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
    seconds: f64,
) -> Result<(), ae::Error> {
    if params.index(SetBeatOrigin) == Some(parameter_index) {
        write_value(params, *BeatOrigin.spec(), checked(BeatOrigin, seconds))?;
    } else if params.index(Preset) == Some(parameter_index) {
        let selection = ae_value(params, Preset)? as i32;
        if let Some(values) = preset_values(selection) {
            for &spec in SPECS.iter().filter(|spec| {
                !matches!(
                    spec.id,
                    Preset
                        | Amount
                        | SpeedUnit
                        | Tempo
                        | BeatInterval
                        | BeatOrigin
                        | SharedEventStart
                )
            }) {
                let value = values
                    .iter()
                    .find(|(id, _)| *id == spec.id)
                    .map_or_else(|| spec.reset_value(), |(_, value)| *value);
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
        parameter_changed(params, Preset.parameter_index(), 0.0).unwrap();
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
    fn beat_settings_survive_presets_and_reset_with_time_settings() {
        with_params(|params| {
            set_menu(params, SpeedUnit, 2);
            set_float(params, Tempo, 150.0);
            set_menu(params, BeatInterval, 4);
            set_menu(params, SharedEventStart, 2);
            let visible = |params: &ae::Parameters<Id>, id: Id| {
                shown(id.spec().show, |id| ae_value(params, id)).unwrap()
            };
            // A supervised button callback supplies the current effect time.
            parameter_changed(params, SetBeatOrigin.parameter_index(), -0.125).unwrap();
            assert!(visible(params, BeatOrigin));
            assert!(!visible(params, SharedEventStart));
            select_preset(params, 3);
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

            parameter_changed(params, TimeReset.parameter_index(), 0.0).unwrap();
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
            let fire =
                |params: &mut ae::Parameters<Id>, context: &mut PF_Context, kind, x, released| {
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
                    crate::time_graph::event(ae::InData::from_raw(&input), params, &mut event)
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
            select_preset(params, 5);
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
                parameter_changed(params, SlideUnit.parameter_index(), 0.0).unwrap();
                let plan = read_params(params).prepare(0.0, BOUNDS, [1.0; 2]);
                assert_eq!(plan.slide, expected);
                for id in [SlideX, SlideY, SlidePercentX, SlidePercentY] {
                    let is_shown = shown(id.spec().show, |id| ae_value(params, id)).unwrap();
                    assert_eq!(is_shown, pair.contains(&id));
                    let flags = unsafe { params.get(id).unwrap().as_ref().uu.change_flags };
                    assert_eq!(flags, 0);
                }
            }
            parameter_changed(params, SlideReset.parameter_index(), 0.0).unwrap();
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
            parameter_changed(params, TimeReset.parameter_index(), 0.0).unwrap();
            let still = read_params(params);
            assert_eq!(still.motion.mode, Mode::Static);
            assert_eq!(
                still.slide.value.distance,
                SlideDistance::Pixels([20.0, 35.0])
            );
            assert_eq!(still.rotation.value.degrees, 42.0);
            let flags = unsafe { params.get(SlideX).unwrap().as_ref().uu.change_flags };
            assert_eq!(flags, 0);
            parameter_changed(params, SlideReset.parameter_index(), 0.0).unwrap();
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

            parameter_changed(params, MotionBlurReset.parameter_index(), 0.0).unwrap();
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
            parameter_changed(params, RgbReset.parameter_index(), 0.0).unwrap();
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

            parameter_changed(params, TimeReset.parameter_index(), 0.0).unwrap();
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
            parameter_changed(params, TimeReset.parameter_index(), 0.0).unwrap();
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
