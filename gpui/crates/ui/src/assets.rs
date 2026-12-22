//! Embedded raster images: file-type icons, empty-state illustrations and the
//! app icon. Interface glyphs (sidebar, toolbar, row actions, dialogs, menus)
//! are Lucide icons served by `gpui-kit-assets`.
//!
//! `AppAssets` serves our own files first and falls back to GPUI Kit's bundled
//! Lucide icons, so one asset source covers both the kit components and the
//! images this interface draws directly (`img("thunder/fic_…")`, etc.).

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

/// The asset source registered with the application.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppAssets;

macro_rules! embedded {
    ($($path:literal),* $(,)?) => {
        fn embedded(path: &str) -> Option<&'static [u8]> {
            match path {
                $($path => Some(include_bytes!(concat!("../assets/", $path))),)*
                _ => None,
            }
        }

        fn embedded_paths() -> &'static [&'static str] {
            &[$($path),*]
        }
    };
}

embedded! {
    "thunder/empty.recycle.dark.png",
    "thunder/empty.recycle.light.png",
    "thunder/empty.task.download.png",
    "thunder/fic_apk.png",
    "thunder/fic_bt.png",
    "thunder/fic_btfolder.png",
    "thunder/fic_dmg.png",
    "thunder/fic_document.png",
    "thunder/fic_excel.png",
    "thunder/fic_exe.png",
    "thunder/fic_folder.png",
    "thunder/fic_gif.png",
    "thunder/fic_html.png",
    "thunder/fic_image.png",
    "thunder/fic_ipa.png",
    "thunder/fic_iso.png",
    "thunder/fic_music.png",
    "thunder/fic_pdf.png",
    "thunder/fic_ppt.png",
    "thunder/fic_text.png",
    "thunder/fic_unknown.png",
    "thunder/fic_video.png",
    "thunder/fic_videom3u8.png",
    "thunder/fic_word.png",
    "thunder/fic_zip.png",
    "app-icon.png",
}

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = embedded(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths: Vec<SharedString> = embedded_paths()
            .iter()
            .filter(|name| name.starts_with(path))
            .map(|name| (*name).into())
            .collect();
        paths.extend(gpui_kit::assets::AllAssets.list(path)?);
        Ok(paths)
    }
}

/// Asset paths the shell and the download list draw directly.
pub mod icon {
    pub const APP_ICON: &str = "app-icon.png";
    pub const EMPTY_RECYCLE_DARK: &str = "thunder/empty.recycle.dark.png";
    pub const EMPTY_RECYCLE_LIGHT: &str = "thunder/empty.recycle.light.png";
    pub const EMPTY_TASK_DOWNLOAD: &str = "thunder/empty.task.download.png";
    pub const FIC_APK: &str = "thunder/fic_apk.png";
    pub const FIC_BT: &str = "thunder/fic_bt.png";
    pub const FIC_BTFOLDER: &str = "thunder/fic_btfolder.png";
    pub const FIC_DMG: &str = "thunder/fic_dmg.png";
    pub const FIC_DOCUMENT: &str = "thunder/fic_document.png";
    pub const FIC_EXCEL: &str = "thunder/fic_excel.png";
    pub const FIC_EXE: &str = "thunder/fic_exe.png";
    pub const FIC_FOLDER: &str = "thunder/fic_folder.png";
    pub const FIC_GIF: &str = "thunder/fic_gif.png";
    pub const FIC_HTML: &str = "thunder/fic_html.png";
    pub const FIC_IMAGE: &str = "thunder/fic_image.png";
    pub const FIC_IPA: &str = "thunder/fic_ipa.png";
    pub const FIC_ISO: &str = "thunder/fic_iso.png";
    pub const FIC_MUSIC: &str = "thunder/fic_music.png";
    pub const FIC_PDF: &str = "thunder/fic_pdf.png";
    pub const FIC_PPT: &str = "thunder/fic_ppt.png";
    pub const FIC_TEXT: &str = "thunder/fic_text.png";
    pub const FIC_UNKNOWN: &str = "thunder/fic_unknown.png";
    pub const FIC_VIDEO: &str = "thunder/fic_video.png";
    pub const FIC_VIDEOM3U8: &str = "thunder/fic_videom3u8.png";
    pub const FIC_WORD: &str = "thunder/fic_word.png";
    pub const FIC_ZIP: &str = "thunder/fic_zip.png";
}
