### Fixed

- **32-bit Windows without a graphics driver: MDM offers Mesa's software drawing** ([#2728](https://github.com/anefzaoui/misterdownloadmanager/issues/2728)): on 32-bit Windows 10 and 11, Windows' own software renderer can't draw MDM, so on a PC without its graphics card's driver (or a virtual machine) MDM only said it couldn't open its windows. It now asks first, as Windows 7's build does, whether to download Mesa's software renderer (llvmpipe), and starts again with it.
