# Minutely tray app

The menu-bar app: Tauri 2, with Rust in `src-tauri/` and React and TypeScript in `src/`. It bundles four sidecars, built before the app: the `notes` CLI from `../capture`, `minutely-mcp` from `../crates/mcp`, and `whisper-cli` and `whisper-server` from a pinned whisper.cpp release (`scripts/build-whisper.sh`, needs `brew install cmake`).

```sh
npm install
npm run tauri dev     # run it
npm run tauri build   # make Minutely.app
```

See the [README](../README.md) for what it does, and how to build and release it.
