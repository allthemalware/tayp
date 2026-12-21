# Tayp

> **Early build (0.1.0-alpha.1).** Expect rough edges. Parameters, presets and the saved state of a
> project can change between builds, it has been tried in Bitwig on Linux and nowhere else, and
> many constants are estimates ([`docs/MEASUREMENTS_WANTED.md`](docs/MEASUREMENTS_WANTED.md)).
> Don't put it on anything you can't redo.

Tayp is a [CLAP](https://cleveraudio.org) audio effect of tape machines as physical models: VHS
(linear and Hi-Fi sound), compact cassette with Dolby B, microcassette, quarter-inch open reel, up to
five generations of dubs, and the telephone line in front of an answering machine. Nothing is
painted on: each effect comes from the physics of the machine, where it happens in the signal path.
128 presets, and an editor drawn in software.

The VHS sound path is [vhs-phys](https://github.com/allthemalware/vhs-phys)'s, used as a library.

## Screenshots

<p align="center">
<a href="docs/img/chain-cassette.png"><img src="docs/img/chain-cassette.png" width="49%" alt="The signal chain with a compact cassette: its blocks, settings and measured response"></a>
<a href="docs/img/chain-answering-machine.png"><img src="docs/img/chain-answering-machine.png" width="49%" alt="The signal chain with a microcassette behind a long analog telephone line"></a>
<a href="docs/img/room-vhs.png"><img src="docs/img/room-vhs.png" width="49%" alt="The room around a VHS deck: phone, radio, mains, magnet and shielding"></a>
<a href="docs/img/presets.png"><img src="docs/img/presets.png" width="49%" alt="The preset browser"></a>
</p>

The editor: a cassette on its signal chain, a microcassette behind a long analog line, the room
around a VHS deck, and the preset browser. The response and figures are measured on the machine
as you change it. The pictures are the editor's own frames drawn off screen
(`cargo run --release --example screenshots`), with the meters set by hand.

## Build and install

Needs a recent stable Rust toolchain.

```sh
cargo build --release
cargo test
```

A `.clap` is the built library under another name (on macOS, a bundle). Copy it to one of the
places a host looks:

| OS | Built file | Install as |
| --- | --- | --- |
| Linux | `target/release/libtayp.so` | `~/.clap/tayp.clap` |
| macOS | `target/release/libtayp.dylib`, in a bundle | `~/Library/Audio/Plug-Ins/CLAP/tayp.clap` |
| Windows | `target\release\tayp.dll` | `%COMMONPROGRAMFILES%\CLAP\tayp.clap` |

[`build.yml`](.github/workflows/build.yml) builds all three on every push, runs the tests and
[clap-validator](https://github.com/free-audio/clap-validator) on them, and keeps the result as an
artifact of the run, with the macOS bundle made up. Those builds are unsigned, and
the macOS and Windows ones are untried.

The plugin is `vhs-phys.tayp`, one stereo input and one stereo output.

## Docs

[`docs/TAYP.md`](docs/TAYP.md) says how it works, what was measured and what is not modelled.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Measurements of real machines are the most useful thing
you can send.

## Licence and credits

[PolyForm Noncommercial 1.0.0](LICENSE): free for any noncommercial purpose; commercial use needs a
separate licence from the author.

The editor uses DejaVu Sans Mono ([licence](assets/LICENSE-DejaVu)); the Rust dependencies keep
their own licences. Dolby, VHS and the other names are used only to say what is modelled; Tayp is
not affiliated with or endorsed by their owners.
