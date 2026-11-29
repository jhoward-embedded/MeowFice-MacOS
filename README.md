# MeowFice (macOS)

Isometric pixel-style cat office. Humans work, cats socialize, a manager delegates. Each human is an OpenCode agent with its own session and permissions.

This is the macOS build of MeowFice. The source is cross-platform — the original Windows repo uses the same agents, prompts, and UI.

## Requirements

- macOS 11+ (Apple Silicon or Intel)
- Rust toolchain (`rustup`) — <https://rustup.rs>
- `opencode` CLI on `PATH`, or set `MEOWFICE_OPENCODE` to its absolute path

The app starts its own `opencode serve` on a free localhost port when a project folder is opened. It looks for OpenCode in this order:

1. `MEOWFICE_OPENCODE` environment variable
2. `~/.opencode/bin/opencode`
3. `/opt/homebrew/bin/opencode` (Apple Silicon Homebrew)
4. `/usr/local/bin/opencode` (Intel Homebrew)
5. whatever `opencode` resolves to on `PATH`

## Run

```sh
cargo run --release
```

Or build a `.app` bundle:

```sh
cargo install cargo-bundle
cargo bundle --release
open target/release/bundle/osx/MeowFice.app
```

If macOS blocks the downloaded/built app, run `xattr -dr com.apple.quarantine MeowFice.app` or right-click → Open. Code signing/notarization is not configured here.

## Releases

`.github/workflows/release.yml` builds both macOS architectures and attaches DMGs to a GitHub release when a `v*` tag is pushed:

```sh
git tag v0.1.0
git push origin v0.1.0
```

To build without publishing, run **Release (macOS)** from the Actions tab; the DMGs are uploaded as workflow artifacts. `.github/workflows/ci.yml` builds and tests on every push to `master`/`main` and on pull requests.

The release app is ad-hoc signed, not notarized. Users may need to right-click → Open or clear the quarantine flag once.

## Use

1. Click **Open project folder** and pick the project the office should work on.
2. Select **Dana (manager)** and give an order. Dana replies with `ASSIGN: worker: task` lines; MeowFice routes each line to that human's session.
3. Select a worker to assign work directly, start/interrupt a session, or inspect token use.
4. Click a cat to pet it, call it to the manager, or send it home. Cats walk to the manager when a human finishes a task.
5. **All hands** sends the same job to every human in parallel.

Scene controls: mouse wheel zooms, drag pans.

## Images and files

Give the manager a screenshot along with the order, and it can look at it before delegating.

- **⌘V** in an order box pastes a screenshot or image from the clipboard (or files copied in Finder). If the shortcut is swallowed by macOS, use the **Paste** button — it reads the clipboard directly.
- **Attach** picks images, PDFs, and text files; dropping files on the window works too.
- Attached files are sent with the next order. When the manager delegates with `ASSIGN`, the files are forwarded to those workers too.
- Images need a model with image input; a text-only model receives a note instead.

## Custom OpenAI-compatible endpoint

Settings → Base URL, API key, **Fetch models**, pick a model. **Save and restart server** writes a generated config and restarts OpenCode. Existing global providers are preserved. Per-staff model dropdowns override the default model.

## Where settings live

- App settings: `~/Library/Application Support/MeowFice/settings.json`
- Generated OpenCode config: `~/Library/Application Support/MeowFice/opencode.json`
- OpenCode's own global config (merged): `~/.config/opencode/opencode.json`

## Layout

- `src/app.rs` — UI, task board, manager delegation, cat behavior
- `src/scene.rs` — isometric renderer (rooms, cubicles, humans, cats)
- `src/bridge.rs` — OpenCode v2 REST + SSE bridge
- `src/model.rs` — staff definitions, settings, config generation
