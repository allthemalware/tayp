# Tayp

> **Beta (0.1.0-beta.1).** Projects you save now will open in later versions, but the sound can
> still change while Tayp is in beta ([what stays the same](#what-stays-the-same)). It has been used
> in Bitwig on Linux; on macOS and Windows it passes automated tests, and nobody has yet tried it in
> a host there.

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

## Download and install

Get the archive for your system from the [releases](https://github.com/allthemalware/tayp/releases)
and copy the `tayp.clap` in it to the folder your host looks in. The host must load CLAP plugins.

| System | Copy `tayp.clap` to |
| --- | --- |
| Linux, x86-64 | `~/.clap/` |
| macOS 11 or later, Apple silicon and Intel | `~/Library/Audio/Plug-Ins/CLAP/` |
| Windows 10 or later, x86-64 | `C:\Program Files\Common Files\CLAP\` |

The macOS build is not notarised by Apple, so macOS blocks it once downloaded. After copying it, run
`xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/tayp.clap` in Terminal.

If it clicks when you jump to another place on the timeline, use a larger buffer: 256 samples are
enough for one machine, or one with a copy; use 512 for three or more generations or the digital
answering machine.

## What stays the same

From 0.1.0-beta.1 on, a later version opens the projects of an earlier one with every setting as it
was. The plugin's id (`link.allthemalware.tayp`), the parameters with their ids and choices, and the
presets' places and names do not change; new ones are added at the end.

The sound is not fixed yet. Many constants are estimates
([`docs/MEASUREMENTS_WANTED.md`](docs/MEASUREMENTS_WANTED.md)), and a better one can change how a
project sounds. The [changelog](CHANGELOG.md) lists every such change; from 1.0 on the sound stays
too. To keep the sound of something finished, export it or keep the version it was made with.

## Build

Needs a recent stable Rust toolchain.

```sh
cargo build --release
cargo test
```

A `.clap` is the built library (`target/release/libtayp.so` on Linux, `tayp.dll` on Windows) under
another name; on macOS it is a bundle, which [`packaging/package.sh`](packaging/package.sh) makes.
[`build.yml`](.github/workflows/build.yml) builds all three systems on every push, runs the tests and
[clap-validator](https://github.com/free-audio/clap-validator) on them, and keeps the archives as a
download of the run. The plugin has one stereo input and one stereo output.

## Docs

[`docs/TAYP.md`](docs/TAYP.md) says how it works, what was measured and what is not modelled.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Measurements of real machines are the most useful thing
you can send.

## Licence and credits

[PolyForm Noncommercial 1.0.0](LICENSE): free for any noncommercial purpose; commercial use needs a
separate licence from the author. Music is an exception: you may sell and be paid for what you make
with Tayp ([`MUSIC-PERMISSION.md`](MUSIC-PERMISSION.md)).

The editor uses DejaVu Sans Mono ([licence](assets/LICENSE-DejaVu)); the Rust dependencies keep
their own licences ([`THIRD-PARTY-LICENSES.txt`](THIRD-PARTY-LICENSES.txt)). Dolby, VHS and the
other names are used only to say what is modelled; Tayp is not affiliated with or endorsed by their
owners.
