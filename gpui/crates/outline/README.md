# gpui-outline

Development outlines for [GPUI](https://crates.io/crates/gpui) applications: a 1px stroke over
every box a window painted, and over every element's layout box — so a screen's structure can be
reviewed at a glance instead of element by element.

Two halves, each blind where the other sees:

- **painted boxes** (magenta) — every rect the window drew (a background, a border), stroked again
  above the content, from gpui's scene of the frame before.
- **layout boxes** (red) — every element's own bounds, under its background, from gpui's
  `DebugBelow`: the transparent containers the first half cannot see.

## Install

```toml
[dependencies]
gpui-outline = { version = "0.1", features = ["painted"] }
```

`painted` turns on gpui's `bench-support` (where `Window::rendered_scene` lives), which brings
criterion and friends into the build. Leave it off to use only the layout half.

## Use

```rust
use gpui_outline::Mode;

// Once, where the view is built (`Context<_>` of any view type):
gpui_outline::setup(cx, Mode::from_process_env());

// Last child of the root view, so it paints above everything:
div()
    .size_full()
    .child(app_content)
    .child(gpui_outline::overlay())
```

Then run with `GPUI_OUTLINE=1` (or pass `Mode::from_env("YOUR_APP_OUTLINE")` to use a variable
named after your application instead).

| value | draws |
| --- | --- |
| `1`, `all`, anything else | both halves |
| `boxes` / `painted` | the magenta painted boxes only (no hover text) |
| `layout` | the red layout boxes only |
| `0`, unset | nothing |

## Notes

- `Mode::Layout` is gpui's `DebugBelow`, which only exists in debug builds (`debug_assertions`); a
  release build has no red boxes. The painted half is the one that needs the feature and the scene.
- The overlay is an absolutely positioned canvas drawn last: it changes no layout, and with the
  mode off it is an empty element.
- Both halves lean on gpui internals (`rendered_scene`, `DebugBelow`), so the gpui version is
  pinned to the one they were written against (0.3).