# Aeraki

A **physically modelled wind instrument**, as a desktop app for macOS,
Windows and Linux and a **CLAP, VST3, LV2 and AU plugin**. Audio, MIDI and
plugin formats come from **Ichos**; the front panel is drawn with **ichos-vello** (vector
graphics on the GPU, vintage theme), with a **crug** (egui) panel as the fallback where
Vello can't run, or when `ICHOS_GUI=egui` is set.

Six instruments: **flute, recorder, pan flute, shakuhachi, clarinet and
saxophone**.

![The Aeraki front panel](docs/screenshot.png)

Re-render the screenshot with `cargo run --release --example vello_screenshot -- docs/screenshot.png`.

## Run

Aeraki sits next to its two libraries:

```
projects/
├── Ichos/
├── crug/
└── Aeraki/   ← this folder
```

```bash
cargo run --release                              # the desktop app on the default output
cargo run --release -- --list-devices            # list audio devices
cargo run --release -- --output "MacBook Pro Speakers" --buffer 128

cargo run --release --example demo               # every instrument and preset → target/demo/*.wav

cargo ichos bundle aeraki --format all --release # .clap, .vst3, .component (macOS) in target/bundled
cargo ichos bundle aeraki --format lv2 --release # .lv2
cargo ichos install aeraki --release             # build them and copy them to your plugin folders
cargo ichos validate aeraki --release            # run whichever validators are installed
tools/bundle-macos.sh                            # target/bundle/Aeraki.app, with its icon
cargo test
```

Play it with a MIDI keyboard, the on-screen keys, or `A W S E D F T G Y H U
J K O L P ;` on your computer keyboard (`Z` and `X` change octave).

## How it makes its sound

Aeraki doesn't play back samples or stack oscillators. Each instrument is a
**digital waveguide**: a simulation of a wave travelling up and down a tube.

- **The bore** is a delay line as long as one trip of the wave along the
  tube and back. A lowpass in the loop stands for the tube's losses and its
  open end, which take more from high harmonics than low ones.
- **The excitation** turns the player's steady breath into oscillation:
  - **Jet** (flute, recorder, pan flute, shakuhachi): breath crosses the
    mouth hole as a jet, which takes about half a period to reach the edge,
    and a cubic nonlinearity flips it in and out of the pipe. A tighter
    embouchure shortens the jet: the tone brightens and gets close to
    overblowing into the next register, just like on a real flute.
  - **Reed on a cylinder** (clarinet): a reed valve, closed at the
    mouthpiece and open at the bell. The wave inverts on every trip, so the
    clarinet plays an octave below its length and favours odd harmonics:
    its hollow, woody colour.
  - **Reed on a cone** (saxophone): the reed sits 40% of the way along a
    tube, which brings back the even harmonics of a conical bore.
- **Around the model**: breath noise fed into the bore (it's what makes
  the tone flutter and breathe), the air heard around the instrument, a
  tongued *chiff* at each attack, vibrato that fades in after a note
  settles, slow human drift in pitch and breath, body resonances, radiation
  from the open end, and a hall.

Because the model plays the physics, the playing behaviour comes for free:
notes take a moment to speak, soft notes are darker than loud ones, slurs
bend the tube's length without a new attack, and pushing the breath or the
embouchure too far makes the instrument crack into its next register.

Every loop element delays the wave a little, so each voice takes those
delays off the bore's length to stay in tune. The jet also bends the pitch;
that pull was measured from the model and is cancelled out. The tests check
every instrument is within 15 cents from G3 to G5 at 44.1, 48 and 96 kHz.

## Controls

| Section | Controls |
|---|---|
| **Instrument** | Flute, Recorder, Pan Flute, Shakuhachi, Clarinet, Sax; **Pressure** (how hard it's blown), **Embouchure** (jet length on flutes; lip pressure on the **Reed** for clarinet and sax), **Tone** (dark to bright), **Body** |
| **Breath** | **Noise** (breath in the bore), **Air** (breath heard around the tone), **Chiff** (the tongued attack), **Human** (slow drift), **Attack**, **Release** |
| **Vibrato** | **Rate**, **Depth**, **Delay** (how long after the attack it fades in) |
| **Room** | **Reverb**, **Decay** |
| **Playing** | **Mono** (every note tongued), **Legato** (overlapping notes slur), **Poly** (chords, up to 8); **Breath from** Velocity, Mod Wheel, Breath CC (CC 2) or Pressure (aftertouch); **Glide**, **Octave** |

When breath comes from a controller, the controller *is* the player's
breath: no breath, no sound. Otherwise the mod wheel adds vibrato.

## Presets

Concert Flute, Breathy Alto Flute, Baroque Recorder, Tin Whistle, Andean Pan
Pipes, Stopped Pipes in a Hall, Shakuhachi Meditation, Bamboo in the Mist,
Warm Clarinet, Bass Clarinet, Smoky Tenor Sax, Bright Soprano Sax, Woodwind
Section and Breath Controller.

## Layout

| File | What it holds |
|---|---|
| `src/dsp/waveguide.rs` | The fractional delay line, loop filters, jet and reed tables |
| `src/dsp/instrument.rs` | Each instrument's proportions, losses, breath and body |
| `src/dsp/voice.rs` | One player: breath, the bore models, and the sound around them |
| `src/dsp/mod.rs` | The engine: voices, expression, the fixed control grid, the room |
| `src/params.rs` | Every automatable parameter |
| `src/ui/vello.rs` | The Vello front panel: knobs, painted scope, vibrato display and keyboard |
| `src/ui/classic.rs` | The crug (egui) fallback panel |
| `presets/` | Factory presets |
| `tests/render.rs` | Tuning, harmonics, legato, breath control, presets, block-size independence |

## License

MIT
