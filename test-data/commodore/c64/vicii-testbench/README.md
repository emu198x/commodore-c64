# VICE's VIC-II test programs

[`cases.tsv`](cases.tsv) lists 273 runs of VICE's VIC-II test programs and the
result each one gives here. The nightly run fails if any result changes,
whether a picture breaks, starts to match, or is only wrong in a new way.

The list comes from `c64-testlist.in` in VICE's `testprogs/testbench`, and the
programs and reference pictures from `testprogs/VICII`, both at Subversion
revision 46553. They are not in this repository.

## Columns

- `program` and `reference`: paths under `testprogs/VICII`. A `-` means that
  the program checks itself and writes its verdict to `$D7FF`.
- `chip`: the 6569 is the PAL breadbin C64, the 8565 the PAL C64C, the 6567 the
  NTSC breadbin and the 8562 the NTSC C64C. Where VICE's list names no chip, it
  is the 6569 or 6567.
- `cycles`: how long VICE's list lets the program run, from power-on. A program
  that writes its verdict stops there.
- `expected`: `pass`, or the exact wrong result. For a picture, that is the
  number of dots that differ and the start of the SHA-256 of the colour
  indices we drew. Colours are compared as in the
  [VIC-II survey](../../../../processes/c64-vicii-vice-survey.md).
- `reason`: what is wrong. A known failure must have one.

225 runs pass. Of the other 48, 15 are faults recorded as issues. In the
remaining 33 we disagree with the reference picture, but it isn't clear that we
are wrong: some references are older than the program, some were drawn by hand
to match one real chip, and VICE's own list calls many of them unsafe. VICE 3.10
draws exactly the same dots as we do in 32 of them. The other is `fetchsplit`
on the 8565, where real chips vary.

## Not in the list

VICE's list has 88 more entries that can't run here:

- 43 automatic programs for the 6567R56A, a chip no C64 here has yet;
- 41 interactive programs, which need a person to press keys and look;
- 4 programs that VICE runs with its own analyser.

## When a result changes

Run the list yourself and write the new table to a file:

```sh
VICII_TESTLIST_OUTPUT=/tmp/cases.tsv cargo test --release \
  -p emu198x-runtime-commodore-c64 --test vicii_testbench testlist -- --include-ignored
```

It needs the C64 ROMs and VICE's programs; the top of
[`vicii_testbench.rs`](../../../../crates/emu198x-runtime-commodore-c64/tests/vicii_testbench.rs)
says where. If a fix made a program pass, copy its new row. If something broke,
fix it. Only record a new wrong result once you know what is wrong, and write
that in `reason`: the file marks such rows `EXPLAIN THIS`.
