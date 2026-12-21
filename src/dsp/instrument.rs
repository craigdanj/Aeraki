//! The instruments: each is one of three bore models with its own
//! proportions, losses, breath and body.

/// How the instrument makes its tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Model {
    /// An air jet across an edge (flutes, recorder, pan pipes): a jet delay
    /// feeding a cubic, coupled to an open-open bore. Every harmonic.
    Jet,
    /// A single reed on a cylindrical bore (clarinet): closed at the reed,
    /// open at the bell, so mostly odd harmonics and an octave lower than
    /// the bore's length suggests.
    Reed,
    /// A single reed on a conical bore (saxophone): the cone is modelled
    /// with the reed part-way along a tube, which brings back the even
    /// harmonics.
    Conical,
}

/// The instruments on the panel, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Instrument {
    #[default]
    Flute,
    Recorder,
    PanFlute,
    Shakuhachi,
    Clarinet,
    Saxophone,
}

/// One instrument's physical proportions and character.
#[derive(Debug, Clone, Copy)]
pub struct Recipe {
    pub model: Model,
    /// Jet: the jet's delay as a share of the bore's. Shorter jets overblow
    /// into higher registers; the embouchure control scales it.
    pub jet_ratio: f32,
    /// Jet: the jet bends the pitch as well as the tone. Measured from the
    /// model, the error in cents is `pull·(stretch - 1) + offset +
    /// tilt·octaves above middle C`, where `stretch` scales the jet; the
    /// voice plays that much flat or sharp to cancel it.
    pub jet_tuning: (f32, f32, f32),
    /// Jet: how much of the bore's wave reaches the jet and the far end.
    pub jet_reflection: f32,
    pub end_reflection: f32,
    /// Conical: where the reed sits along the tube, 0..1.
    pub reed_position: f32,
    /// Reed: the reed table at rest, and how fast it closes; the embouchure
    /// control (lip pressure) moves both.
    pub reed_offset: f32,
    pub reed_slope: f32,
    /// Blowing pressure at the breath control's minimum and maximum.
    pub pressure: (f32, f32),
    /// Breath noise into the model at the noise control's maximum.
    pub noise: f32,
    /// The loop lowpass's pole at the tone control's darkest and brightest.
    pub damping: (f32, f32),
    /// The loop's loss at the open end.
    pub loss: f32,
    /// Two body resonances: (Hz, Q, gain).
    pub body: [(f32, f32, f32); 2],
    /// The audible air around the tone: band centre (Hz) and Q.
    pub air: (f32, f32),
    /// The tongued or edge "chiff" at the attack: band centre (Hz).
    pub chiff: f32,
    /// How far full vibrato moves the pitch (cents) and the breath (share).
    pub vibrato_cents: f32,
    pub vibrato_breath: f32,
    /// Output gain, to level the instruments against each other.
    pub level: f32,
}

impl Instrument {
    pub const ALL: [Instrument; 6] = [
        Instrument::Flute,
        Instrument::Recorder,
        Instrument::PanFlute,
        Instrument::Shakuhachi,
        Instrument::Clarinet,
        Instrument::Saxophone,
    ];

    /// What the embouchure knob means for this instrument.
    pub fn embouchure_name(self) -> &'static str {
        match self.recipe().model {
            Model::Jet => "EMBOUCHURE",
            Model::Reed | Model::Conical => "REED",
        }
    }

    pub fn recipe(self) -> Recipe {
        let flute = Recipe {
            model: Model::Jet,
            jet_ratio: 0.48,
            jet_tuning: (-395.0, 2.0, 15.5),
            jet_reflection: 0.5,
            end_reflection: 0.5,
            reed_position: 0.0,
            reed_offset: 0.0,
            reed_slope: 0.0,
            pressure: (0.80, 1.25),
            noise: 0.16,
            damping: (0.78, 0.45),
            loss: 1.0,
            body: [(820.0, 2.0, 0.25), (2_600.0, 3.0, 0.2)],
            air: (3_600.0, 1.6),
            chiff: 2_800.0,
            vibrato_cents: 9.0,
            vibrato_breath: 0.10,
            level: 0.9,
        };
        match self {
            Instrument::Flute => flute,
            // a fipple fixes the jet: purer, steadier, less breath
            Instrument::Recorder => Recipe {
                jet_ratio: 0.50,
                jet_tuning: (-389.0, -11.0, 10.5),
                pressure: (0.80, 1.10),
                noise: 0.08,
                damping: (0.72, 0.40),
                body: [(1_100.0, 2.5, 0.3), (3_200.0, 3.0, 0.15)],
                air: (4_500.0, 2.0),
                chiff: 3_500.0,
                vibrato_cents: 6.0,
                vibrato_breath: 0.06,
                level: 0.85,
                ..flute
            },
            // stopped pipes blown across the top: hollow and very airy
            Instrument::PanFlute => Recipe {
                jet_ratio: 0.52,
                jet_tuning: (-489.0, -24.0, 17.0),
                end_reflection: 0.42,
                pressure: (0.80, 1.20),
                noise: 0.30,
                damping: (0.84, 0.58),
                body: [(600.0, 1.6, 0.3), (1_800.0, 2.0, 0.15)],
                air: (2_400.0, 1.2),
                chiff: 2_000.0,
                vibrato_cents: 7.0,
                vibrato_breath: 0.14,
                level: 1.0,
                ..flute
            },
            // a long bamboo flute with a sharp edge: dark, breathy, bendy
            Instrument::Shakuhachi => Recipe {
                jet_ratio: 0.50,
                jet_tuning: (-411.0, -8.0, 19.5),
                jet_reflection: 0.55,
                pressure: (0.85, 1.35),
                noise: 0.38,
                damping: (0.86, 0.62),
                body: [(480.0, 1.4, 0.35), (1_400.0, 2.0, 0.2)],
                air: (1_900.0, 1.0),
                chiff: 1_600.0,
                vibrato_cents: 14.0,
                vibrato_breath: 0.18,
                level: 1.0,
                ..flute
            },
            Instrument::Clarinet => Recipe {
                model: Model::Reed,
                reed_offset: 0.7,
                reed_slope: -0.3,
                pressure: (0.60, 0.95),
                noise: 0.14,
                damping: (0.55, 0.25),
                loss: 0.95,
                body: [(1_500.0, 1.8, 0.2), (3_000.0, 2.5, 0.15)],
                air: (2_800.0, 1.5),
                chiff: 1_800.0,
                vibrato_cents: 5.0,
                vibrato_breath: 0.06,
                level: 2.4,
                ..flute
            },
            Instrument::Saxophone => Recipe {
                model: Model::Conical,
                reed_position: 0.4,
                reed_offset: 0.7,
                reed_slope: 0.3,
                pressure: (0.60, 0.95),
                noise: 0.16,
                damping: (0.55, 0.22),
                loss: 0.95,
                body: [(700.0, 1.5, 0.3), (2_200.0, 2.0, 0.25)],
                air: (2_200.0, 1.2),
                chiff: 1_500.0,
                vibrato_cents: 12.0,
                vibrato_breath: 0.08,
                level: 1.45,
                ..flute
            },
        }
    }
}
