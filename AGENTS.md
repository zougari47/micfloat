# MicFloat

Speech-to-text desktop app for Linux: an overlay records the mic, sends the audio to Speechmatics, and copies the transcript to the clipboard. Tauri 2 (Rust) + React 19 + Tailwind 4, with Bun as the package manager.

## Commands

- Run: `bun tauri dev` from the repo root. It starts Vite on the fixed port 1420, so a second instance fails until the first one stops.
- Verify the frontend: `bun run build` (type-check plus bundle).
- Verify Rust: `cargo check` inside `src-tauri/`.
- These two checks are the whole safety net; the repo has no tests, linter or formatter.
- Keep `src-tauri/target/`: a cold build compiles about 550 crates.

## Two windows

The app is two webviews, each with its own Vite entry:

| Window | Entry | Role |
|---|---|---|
| `main` | `index.html` → `src/main.tsx` → `src/app.tsx` | Launch / Setup / Settings tabs |
| `overlay` | `overlay.html` → `src/overlay-main.tsx` → `src/overlay.tsx` | Record, transcribe, copy |

A new window is registered in four places: its HTML entry, `build.rollupOptions.input` in `vite.config.ts`, `app.windows` in `src-tauri/tauri.conf.json`, and `windows` in `src-tauri/capabilities/default.json`.

## Overlay lifecycle

All of the Rust side lives in `src-tauri/src/lib.rs`.

- Both windows are created hidden at startup. `micfloat --overlay` shows only the overlay; otherwise only `main` is shown.
- The frontend opens and closes the overlay through the `toggle_overlay` command. Opening emits `overlay-opened`, which is what restarts the mic, because the overlay webview stays mounted while hidden.
- Closing hides the window, except under `--overlay`, where it exits the process. That one-shot mode is how users bind the app to a system hotkey.

## Audio and transcription

- The mic permission prompt is auto-accepted by a WebKitGTK handler in `lib.rs` that is compiled for Linux only. Other platforms have no equivalent yet.
- `src/hooks/mic.ts` records raw samples with a `ScriptProcessorNode` and `encodeWAV` in `src/lib/utils.ts` turns them into a WAV file. This replaces `MediaRecorder` on purpose; keep it.
- Transcription runs in the webview, in `src/lib/speechmatics.ts`, with the language fixed to `en`.
- The API key is in the Tauri store `settings.json` under `api_key`. `src/components/settings.tsx` writes it and `src/overlay.tsx` reads it, each with its own copy of those two names.

## Tauri plugins

A plugin call from the frontend works only once its permission is listed in `src-tauri/capabilities/default.json`. Adding a plugin means the Rust crate, its `.plugin(...)` line in `lib.rs`, the JS package, and that permission.

## Frontend conventions

- Write TypeScript with double quotes and without semicolons, using named exports and lowercase file names.
- Import across folders with the `@/` alias for `src/`.
- Style with the theme tokens defined in `src/style.css` (`bg-background`, `text-muted-foreground`, `text-error`, ...). Tailwind 4 is configured in that CSS file; there is no `tailwind.config`.
- Reuse the primitives in `src/components/ui/`.

## Releases

Pushing a `v*` tag runs `.github/workflows/release.yml`, which builds and publishes the Linux bundles. The version number is repeated in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`; bump all three together.

`src-tauri/.cargo/` holds per-machine build limits and stays out of git.
