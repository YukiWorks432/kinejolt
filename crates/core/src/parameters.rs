use crate::{
    BeatTiming, Blur as BlurShape, Edge, Exposure as ExposureGain, ExposureDirection, Mode, Motion,
    Operator, Rect, RenderPlan, Rotation, Scale, Settings, Shutter, Slide as Translation,
    SlideDistance, SlideSample, SpatialRgb, TransformSample, frequency_from_bpm,
};

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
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
    TimeOrigin = 1106,
    RandomizeByIndex = 1107,
    SpeedUnit = 1112,
    Tempo = 1113,
    AutoZoom = 1114,
    BeatInterval = 1108,
    BeatOrigin = 1109,
    SetBeatOrigin = 1110,
    SharedEventStart = 1111,
}
use Id::*;

#[derive(Clone, Copy)]
pub enum Kind {
    Menu(&'static [&'static str], &'static [&'static str]),
    Number(f64, f64, f64, i16),
    Percent(f64, f64, f64, i16),
    Integer(f64, f64, f64),
    Checkbox(bool),
    GroupStart { collapsed: bool },
    GroupEnd,
    Button,
    Graph,
}

#[derive(Clone, Copy)]
pub enum Show {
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
pub struct Spec {
    pub id: Id,
    pub en: &'static str,
    pub ja: &'static str,
    pub kind: Kind,
    pub show: Show,
}

impl Spec {
    pub fn valid_range(self) -> (f64, f64) {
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
    pub fn reset_value(self) -> f64 {
        match self.id {
            Mode => 5.0,
            BeatInterval => 6.0,
            _ => self.kind.limits().2,
        }
    }

    // 新規適用時の暫定値。使用感の調整はここで行い、リセット時の値と分ける。
    pub fn initial_value(self) -> f64 {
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

pub const BPM_UNIT: f64 = 2.0;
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

pub const SPECS: &[Spec] = &[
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
        id: TimeOrigin,
        en: "Start Time",
        ja: "開始時間",
        kind: Kind::Menu(
            &["Composition Start Time", "Layer Start Time"],
            &["コンポジションの開始時間", "レイヤーの開始時間"],
        ),
        show: Animated,
    },
    Spec {
        id: RandomizeByIndex,
        en: "Randomize Seed by Index",
        ja: "シードの自動変更",
        kind: Kind::Checkbox(true),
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
    Spec {
        id: AutoZoom,
        en: "Auto Zoom",
        ja: "自動ズーム",
        kind: Kind::Percent(0.0, 100.0, 0.0, 1),
        show: Always,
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
    pub fn limits(self) -> (f64, f64, f64) {
        match self {
            Kind::Menu(en, _) => (1.0, en.len() as f64, if en == OCTAVES { 2.0 } else { 1.0 }),
            Kind::Checkbox(default) => (0.0, 1.0, f64::from(u8::from(default))),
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
    pub fn spec(self) -> &'static Spec {
        SPECS
            .iter()
            .find(|spec| spec.id == self)
            .expect("登録済みのパラメーター")
    }

    pub fn parameter_index(self) -> usize {
        SPECS
            .iter()
            .position(|spec| spec.id == self)
            .expect("登録済みのパラメーター")
            + 1
    }
}

pub fn checked(id: Id, raw: f64) -> f64 {
    let spec = id.spec();
    let (min, max) = spec.valid_range();
    if raw.is_finite() {
        raw.clamp(min, max)
    } else {
        spec.initial_value()
    }
}

pub fn read<E>(v: impl Fn(Id) -> Result<f64, E>) -> Result<Settings, E> {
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
        auto_zoom: percent(AutoZoom)?,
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

pub struct SampledFrame {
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

pub fn shutter_samples<E>(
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

pub fn read_transform_sample<E>(
    seconds: f64,
    v: impl Fn(Id) -> Result<f64, E>,
) -> Result<TransformSample, E> {
    Ok(TransformSample {
        seconds,
        motion: motion(&v, v(Amount)? as f32 / 100.0)?,
        slide: slide(&v)?,
        auto_zoom: v(AutoZoom)? as f32 / 100.0,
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

pub fn read_slide_sample<E>(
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
            frequency_from_bpm(v(Tempo)?, numerator, denominator),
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

pub fn shown<E>(show: Show, v: impl Fn(Id) -> Result<f64, E>) -> Result<bool, E> {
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

// 選択肢はパラメーターと同じ単位で記述する。省略した項目は中立値に戻す。
pub fn preset_values(selection: i32) -> Option<&'static [(Id, f64)]> {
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

pub fn preset_value(values: &[(Id, f64)], spec: Spec) -> f64 {
    values
        .iter()
        .find(|(id, _)| *id == spec.id)
        .map_or_else(|| spec.reset_value(), |(_, value)| *value)
}
