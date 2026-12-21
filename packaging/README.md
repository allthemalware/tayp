# Making a release

1. Set the version in `Cargo.toml` and give it a section in `CHANGELOG.md`; its text becomes the
   release's notes.
2. If the dependencies changed, make the third-party notices again (`tests/notices.rs` says when),
   with [cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3:

   ```sh
   cargo about generate --locked --offline -c packaging/about.toml packaging/about.hbs -o THIRD-PARTY-LICENSES.txt
   ```

3. Tag the commit on `main` with `v` and the version (`v0.1.0-beta.1`) and push the tag.
   [`build.yml`](../.github/workflows/build.yml) builds, tests and validates the three platforms
   and makes a draft release with the archives and their checksums.
4. Try the archives, then publish the draft.

`INSTALL.txt` goes into every archive.
