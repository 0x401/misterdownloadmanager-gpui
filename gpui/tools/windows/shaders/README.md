# Precompiled D3D11 shaders for the Windows build

`gpui_renderer_d3d11` (GPUI 0.3.0) compiles its HLSL shaders (`src/shaders.hlsl`
in that crate) with `fxc.exe` on Windows and embeds the resulting `.cso` files
in the program. A cross-build on macOS or Linux has no `fxc.exe`, so the crate's
`build.rs` takes a directory of precompiled `.cso` files from `GPUI_SHADERS_DIR`;
`gpui/tools/build_windows.sh` points it here.

The files were produced from `gpui_renderer_d3d11-0.3.0/src/shaders.hlsl` with
[vkd3d](https://www.winehq.org/vkd3d)'s HLSL compiler (`vkd3d-compiler` from
vkd3d 2.2), which emits Direct3D shader model 4.1 DXBC containers, for each
module (`quad`, `opaque_quad`, `shadow`, `path_tile`, `underline`,
`monochrome_sprite`, `subpixel_sprite`, `polychrome_sprite`) and stage:

    vkd3d-compiler -x hlsl -p vs_4_1 -e <module>_vertex   -b dxbc-tpf -o <module>_vs.cso shaders.hlsl
    vkd3d-compiler -x hlsl -p ps_4_1 -e <module>_fragment -b dxbc-tpf -o <module>_ps.cso shaders.hlsl

If the GPUI version or its `shaders.hlsl` changes, regenerate these files with
a Windows build's `fxc.exe` (from the Windows SDK) or the command above.