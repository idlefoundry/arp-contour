# Working on arp-contour

Ohr's arpeggiator as one crate that Ohr (the DAW) and Olifant (the synth plug-in) both pin
at a commit, so they play the same notes. The README says what it is and how the golden
fixture works.

- **Read `docs/decisions.md` first.** Record the owner's answers there, quoted and dated,
  before building on them; record your own decisions with their reasons and evidence. Never
  write that a check exists unless a test enforces it.
- **What it plays is shared.** A change that alters one emitted note alters Ohr and Olifant.
  Make it on purpose, bless the golden fixture, read its diff, and say in the decisions what
  changed and why. Then both users move their pinned commit and replay.
- **No run-time dependencies**, and nothing `Arp::process` calls may allocate
  (`tests/no_alloc.rs`).
- **Stored things are forever**: the record keys, version 1 of the bytes form, the shape and
  rate names, the order of `Settings::from_params`. Add at the end.
- Checks: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test`. Integration tests are modules of `tests/all/`; only a test that needs a
  process of its own is a file beside it. Break the code once to see a new check fail.
- Heavy runs at `nice -n19`; the machines are shared.
- British spelling, no em dashes.
