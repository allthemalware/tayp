# Changelog

What a new version keeps and what it may change is in the [README](README.md#what-stays-the-same).
Every change to the sound is listed here.

## 0.1.0-beta.1

The first beta, and the first release to download.

### Changed since the alpha

- The plugin's id is now `link.allthemalware.tayp`. **Projects saved with an alpha build do not find
  it**: open them with the alpha, note the settings, and set them again.
- From this version on, projects keep opening in later ones: parameters, choices and presets keep
  their places and names.
- You may sell the music you make with Tayp ([the permission](https://github.com/allthemalware/tayp/blob/main/MUSIC-PERMISSION.md)).

### Fixed

- PAL and EP set together kept the plugin from loading. PAL VHS has no EP, so the deck now runs at
  LP, and the editor says so.
- Saved values load exactly as they were saved.
- VHS gave no usable sound at sample rates of 16 kHz and below.
- A possible crash when the host asked for the latency while settings were changing.

### Known issues

- It has been used in Bitwig on Linux only. On macOS and Windows it passes automated tests, but
  nobody has yet tried it in a host.
- The macOS build is not notarised, so macOS blocks it until you allow it (`INSTALL.txt`).
- Small buffers can click at a loop's start or when a setting changes. 256 samples are enough for
  one machine, or one with a copy; three generations or the digital answering machine need 1024.
- The editor has a fixed size.
