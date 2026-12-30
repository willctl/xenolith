# Xenolith demo

[Watch the 32-second demo](xenolith-demo.mp4) or
[read the Weekend studio page](weekend-studio.md).

Claude Code saves a publishing decision. Codex finds the reason on another
machine. To try it, [connect both apps to one server](../clients.md) or
[sync a project space](../sync.md). The captions work with the sound off.

| Asset | Use |
| --- | --- |
| [Window capture](demo-page.png) | A 449 × 884 screenshot of a library with fictional notes |
| [Poster](poster.png) | The frame at three seconds, 1080 × 1350 |
| [Preview card](xenolith.svg) | A 1200 × 630 image for sharing |
| [README header](header.svg) | The horizontal Xenolith wordmark |

The video uses the window capture. The diagram and conversation illustrate
the workflow. The timing is for the edit. The MP4 uses H.264 at 24 fps,
1080 × 1350, with an original stereo AAC soundtrack.

## Rendering

From the `xenolith` folder, run `npm run icons` first. The video uses the same stone as the tray.

1. When the window has changed, capture it again. Build the window and the server (`npm run build`, then `cargo build --release` in `rust/`), and run the capture with Electron on your PATH:

   ```sh
   electron scripts/capture-window.mjs
   ```

   It starts a throwaway instance on a free port, with `XENOLITH_HOME` and `XENOLITH_DIR` in a temp folder that holds only `weekend-studio.md`, captures the page in a hidden, muted window and writes `demo-page.png`. It uses only the sample project. `--bin`, `--out` and `--tmp` change the server program, the output file and the temp folder.

2. Render the video and the poster. Install the Python packages `Pillow`, `numpy` and `imageio-ffmpeg` (a virtual environment is enough), then run:

   ```sh
   python scripts/render-showcase.py
   ```

   It writes `xenolith-demo.mp4`, `poster.png` and five inspection frames, `frame-*.png`, one per scene. The frames are ignored by git and aren't needed for sharing. The renderer uses the included capture and doesn't connect to a live space or a model provider.

Fonts: Segoe UI on Windows, Avenir Next (Medium and Bold) on macOS. On other systems, or to use other fonts, set `SHOWCASE_FONT` and `SHOWCASE_FONT_BOLD` to a regular and a bold font file. For a collection (`.ttc`), add the face's style or index after a `#`:

```sh
SHOWCASE_FONT="/System/Library/Fonts/HelveticaNeue.ttc#Regular" \
SHOWCASE_FONT_BOLD="/System/Library/Fonts/HelveticaNeue.ttc#Bold" \
python scripts/render-showcase.py
```

Text widths differ a little between fonts, so look at the inspection frames after a font change.
