# Contributing

Tayp is in beta, so bug reports, host reports (which host, which OS, what happened) and
measurements of real machines are the most useful contributions. For anything larger than a fix,
open an issue first.

## Licence

Contributions are under the project's licence, [PolyForm Noncommercial 1.0.0](LICENSE). By sending
one you say you wrote it, or have the right to send it under that licence. Keep the licence and
third-party notices where they are, and give the source of any figure you add.

## Rules of the project

* Every effect comes from the physics of the machine, where it happens in the signal path. No
  tone curve or noise added to stand in for a cause.
* A constant with no measurement behind it is marked `[est]` in the code and listed in
  [`docs/MEASUREMENTS_WANTED.md`](docs/MEASUREMENTS_WANTED.md).
* The audio thread allocates and blocks on nothing (`tests/no_alloc.rs`). Output is a pure function
  of the absolute sample index, so any split of the stream gives the same bits.
* Constants sit at the top of a module with a short comment. Comments say why, not what.
* Projects saved with a released version keep opening (`tests/compatibility.rs`): parameters,
  choices and presets are only added, at the end. A change to the sound has a line in
  [`CHANGELOG.md`](CHANGELOG.md).
* `cargo test` passes, and a new behaviour has a test.

## Pull requests

One change per pull request, with a short imperative subject line. Commit under your own name.
