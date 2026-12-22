# Why this copy exists

softbuffer 0.4.8 tells Wayland to ignore the alpha channel, so the corners
around the pill are black instead of transparent. This copy changes the buffer
format in `src/backends/wayland/buffer.rs` from `Xrgb8888` to `Argb8888`.

Also removed: its tests, benches and development dependencies.

Delete this folder and the `[patch.crates-io]` entry in `native/Cargo.toml`
once iced uses a softbuffer that supports transparency.
