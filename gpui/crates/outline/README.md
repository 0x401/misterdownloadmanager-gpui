# gpui-outline

Development outlines for [GPUI](https://crates.io/crates/gpui) applications: a 1px stroke over the
boxes a screen is made of, so its structure can be reviewed at a glance instead of element by
element.

Two layers, drawn together:

- **every element's box** — gpui's own `DebugBelow`: the transparent containers that paint nothing
  included. gpui draws it, its colour is fixed (red), and it exists in debug builds only.
- **every box that was painted** — stroked again above the content from the last frame's scene, in
  the colour you choose.

## Install

```toml
[dependencies]
gpui-outline = { version = "0.1", features = ["painted"] }
```

`painted` is the coloured layer: it turns on gpui's `bench-support` (where `Window::rendered_scene`
lives), which brings criterion and friends into the build. Without it only the red layout layer is
drawn.

## Use

```rust
// Once, where the view is built (`Context<_>` of any view type). `Some(colour)`
// outlines, `None` draws nothing.
gpui_outline::setup(cx, gpui_outline::from_env("MYAPP_OUTLINE"));

// Last child of the root view, so the painted layer sits above everything:
div()
    .size_full()
    .child(app_content)
    .child(gpui_outline::overlay())
```

`MYAPP_OUTLINE` values:

| value | draws |
| --- | --- |
| `1`, anything not a colour | both layers, painted one in the default magenta |
| `#1f8fff` / `1f8fff` | both layers, painted one in that colour |
| `0`, unset | nothing |

In code: `setup(cx, Some(gpui_outline::default_color()))` for the default,
`setup(cx, Some(rgba(0x1f8fffff).into()))` for your own, `setup(cx, None)` for off.

## Notes

- The layout layer is gpui's `DebugBelow`, which only exists in debug builds (`debug_assertions`),
  and gpui paints it in its own red: **the colour you choose applies to the painted layer**. It also
  makes gpui print the hovered element's id over it, as it does for any use of `DebugBelow`.
- The overlay is an absolutely positioned canvas drawn last: it changes no layout, and with the
  outlines off it is an empty element.
- Both layers lean on gpui internals (`rendered_scene`, `DebugBelow`), so the gpui version is
  pinned to the one they were written against (0.3).
