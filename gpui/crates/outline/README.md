# gpui-outline

Development outlines for [GPUI](https://crates.io/crates/gpui) applications: a 1px red stroke along
every element's bounds, so a screen's skeleton can be reviewed at a glance instead of element by
element.

It is gpui's own `DebugBelow`: gpui strokes each element in `Style::paint` before that element's
background, so an element with an opaque fill hides the stroke over itself and what remains visible
is mostly the containers that paint nothing. The colour is gpui's red — it is not configurable — and
the whole thing exists in debug builds only: gpui compiles that code out of a release build, where
`setup` is a no-op and the crate is nothing else.

## Build

Nothing to switch on: the outlines are gpui's own `DebugBelow`, compiled into **debug builds only**
(`#[cfg(debug_assertions)]` in gpui). So:

```bash
cargo build            # the outlines exist
cargo build --release  # they do not — no code, no dependency, no cost
```

In a workspace, a path or version dependency is enough; there is no feature to enable:

```toml
[dependencies]
gpui-outline = { path = "crates/outline" }   # or `gpui-outline = "0.1"` once published
```

## Use

```rust
// Once, where the view is built (`Context<_>` of any view type).
gpui_outline::setup(cx, gpui_outline::from_env("MYAPP_OUTLINE"));
```

`MYAPP_OUTLINE=1` outlines, `0` or unset does not. No element goes into the view, and there is
nothing else to call: with the flag off — or in any release build — `setup` does nothing.

## Notes

- Every element is stroked, but a stroke is drawn *under* its own element's background, so most of
  them are covered: what you actually see is the boxes whose edges nothing painted over — the
  transparent containers, plus the corners of rounded fills.
- `DebugBelow` also makes gpui print the hovered element's id over it, as it does for any use of
  that flag.
- It leans on a gpui internal (`DebugBelow`), so the gpui version is pinned to the one it was
  written against (0.3).
