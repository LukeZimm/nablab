# Nablab ∇

A 3D graphing calculator for exploring surfaces and learning multivariable calculus.
It runs as a native desktop app and in the browser (WebAssembly). Built in Rust with egui and wgpu.

> **Status:** early development (milestone M0, the app skeleton). See [`overview.md`](overview.md) for the full
> plan, requirements, design decisions and roadmap.

## Build & run

Prerequisites: Rust via `rustup`. `rust-toolchain.toml` installs the right toolchain and the wasm target automatically.

```sh
cargo run -p nablab                 # desktop app
cargo test --workspace              # all tests
cargo build --release -p nablab     # single executable in target/release/
```

Web version (needs [trunk](https://trunkrs.dev): `cargo install --locked trunk`):

```sh
cd crates/nablab
trunk serve                         # http://127.0.0.1:8080, rebuilds on change
trunk build --release               # static site in crates/nablab/dist/
```

Linux build dependencies (Debian/Ubuntu): `libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev`.

## Licence

Source-available under the [PolyForm Strict License 1.0.0](LICENSE): you may use it for noncommercial purposes,
but not modify or redistribute it. This is not an open-source licence. The licence will be revisited before public
release. Contributions are not being accepted yet (see [CONTRIBUTING.md](CONTRIBUTING.md)).
