# emu198x-commodore-datasette

The Datasette tape deck that Commodore's 8-bit machines share, as the machine
sees it: a motor that takes time to start and stop, a sense line that says a key
is down, read pulses, and a write line.

The deck knows nothing about the machine's ports. A machine gives it the motor
and write levels, calls `advance_phi2_cycle` once per CPU cycle, and passes a
returned pulse to whichever chip reads the tape: a CIA's FLAG pin on the C64, a
VIA's CA1 on the VIC-20.

```rust
use emu198x_commodore_datasette::Datasette;
use format198x_commodore_c64_tap::{TapImage, TapSystem, TapVideo};

let mut deck = Datasette::new();
deck.load_tap(TapImage {
    version: 1,
    system: TapSystem::Vic20,
    video: TapVideo::Pal,
    pulses: vec![352, 504],
});
deck.play();
deck.set_motor_on(true);
let pulses = (0..40_000).filter(|_| deck.advance_phi2_cycle()).count();
assert_eq!(pulses, 2);
```

A blank tape records what the machine writes, one pulse per whole wave.
`recorded_tap_image` returns the result, for `format198x-commodore-c64-tap` to
encode. The deck's state is serialisable, for saved states.

Pulse lengths are CPU cycles of the machine the tape was made for. The deck
doesn't convert a tape made for another machine or region.
