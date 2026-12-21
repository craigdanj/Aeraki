//! Every automatable control of the instrument.

use crate::dsp::instrument::Instrument;
use crate::dsp::{Expression, PlayMode};
use ichos::prelude::*;

impl ParamEnum for Instrument {
    const NAMES: &'static [&'static str] = &[
        "Flute",
        "Recorder",
        "Pan Flute",
        "Shakuhachi",
        "Clarinet",
        "Saxophone",
    ];
    fn from_index(index: usize) -> Self {
        Instrument::ALL[index.min(Instrument::ALL.len() - 1)]
    }
    fn index(self) -> usize {
        self as usize
    }
}

impl ParamEnum for PlayMode {
    const NAMES: &'static [&'static str] = &["Mono", "Legato", "Poly"];
    fn from_index(index: usize) -> Self {
        PlayMode::ALL[index.min(PlayMode::ALL.len() - 1)]
    }
    fn index(self) -> usize {
        self as usize
    }
}

impl ParamEnum for Expression {
    const NAMES: &'static [&'static str] = &["Velocity", "Mod Wheel", "Breath CC", "Aftertouch"];
    fn from_index(index: usize) -> Self {
        Expression::ALL[index.min(Expression::ALL.len() - 1)]
    }
    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Params)]
pub struct WindParams {
    pub instrument: EnumParam<Instrument>,
    pub breath: FloatParam,
    pub embouchure: FloatParam,
    pub tone: FloatParam,
    pub body: FloatParam,

    pub noise: FloatParam,
    pub air: FloatParam,
    pub chiff: FloatParam,
    pub humanise: FloatParam,

    pub attack: FloatParam,
    pub release: FloatParam,

    pub vibrato_rate: FloatParam,
    pub vibrato_depth: FloatParam,
    pub vibrato_delay: FloatParam,

    pub mode: EnumParam<PlayMode>,
    pub expression: EnumParam<Expression>,
    pub glide: FloatParam,
    pub octave: IntParam,

    pub reverb: FloatParam,
    pub room: FloatParam,
    pub volume: FloatParam,
}

pub(crate) fn percent(id: &'static str, name: &'static str, default: f32) -> FloatParam {
    FloatParam::new(id, name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
}

pub(crate) fn seconds(
    id: &'static str,
    name: &'static str,
    default: f32,
    min: f32,
    max: f32,
    centre: f32,
) -> FloatParam {
    FloatParam::new(id, name, default, FloatRange::skewed_around(min, max, centre))
        .with_unit(" s")
        .with_decimals(2)
}

impl Default for WindParams {
    fn default() -> Self {
        Self {
            instrument: EnumParam::new("instrument", "Instrument", Instrument::Flute),
            breath: percent("breath", "Breath Pressure", 0.6),
            embouchure: percent("embouchure", "Embouchure", 0.5),
            tone: percent("tone", "Tone", 0.5),
            body: percent("body", "Body", 0.5),

            noise: percent("noise", "Breath Noise", 0.5),
            air: percent("air", "Air", 0.35),
            chiff: percent("chiff", "Chiff", 0.5),
            humanise: percent("humanise", "Humanise", 0.35),

            attack: seconds("attack", "Attack", 0.06, 0.005, 2.0, 0.1),
            release: seconds("release", "Release", 0.12, 0.01, 3.0, 0.2),

            vibrato_rate: FloatParam::new(
                "vibrato_rate",
                "Vibrato Rate",
                5.2,
                FloatRange::Linear { min: 2.0, max: 9.0 },
            )
            .with_unit(" Hz")
            .with_decimals(1),
            vibrato_depth: percent("vibrato_depth", "Vibrato Depth", 0.35),
            vibrato_delay: seconds("vibrato_delay", "Vibrato Delay", 0.35, 0.0, 2.0, 0.4),

            mode: EnumParam::new("mode", "Play Mode", PlayMode::Legato),
            expression: EnumParam::new("expression", "Expression", Expression::Velocity),
            glide: seconds("glide", "Glide", 0.045, 0.0, 0.5, 0.06),
            octave: IntParam::new("octave", "Octave", 0, -2..=2),

            reverb: percent("reverb", "Reverb", 0.3),
            room: seconds("room", "Room Decay", 2.2, 0.3, 10.0, 2.0),
            volume: FloatParam::new(
                "volume",
                "Volume",
                -6.0,
                FloatRange::Linear {
                    min: -40.0,
                    max: 6.0,
                },
            )
            .with_unit(" dB")
            .with_decimals(1),
        }
    }
}
