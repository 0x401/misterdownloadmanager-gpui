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
    "app-icon.png",
    "thunder/fic_apk.png",
    "thunder/fic_bookchm.png",
    "thunder/fic_bookepub.png",
    "thunder/fic_bookmobi.png",
    "thunder/fic_bt.png",
    "thunder/fic_btfolder.png",
    "thunder/fic_captions.png",
    "thunder/fic_cloudcollection.png",
    "thunder/fic_cloudnotes.png",
    "thunder/fic_collection.png",
    "thunder/fic_decompressionfolder.png",
    "thunder/fic_dll.png",
    "thunder/fic_dmg.png",
    "thunder/fic_document.png",
    "thunder/fic_excel.png",
    "thunder/fic_exe.png",
    "thunder/fic_folder.png",
    "thunder/fic_gif.png",
    "thunder/fic_html.png",
    "thunder/fic_image.png",
    "thunder/fic_insure.png",
    "thunder/fic_ipa.png",
    "thunder/fic_ipsw.png",
    "thunder/fic_iso.png",
    "thunder/fic_key.png",
    "thunder/fic_magnet.png",
    "thunder/fic_music.png",
    "thunder/fic_myresources.png",
    "thunder/fic_numbers.png",
    "thunder/fic_pages.png",
    "thunder/fic_pdf.png",
    "thunder/fic_pkg.png",
    "thunder/fic_ppt.png",
    "thunder/fic_smallstation.png",
    "thunder/fic_smb.png",
    "thunder/fic_text.png",
    "thunder/fic_unknown.png",
    "thunder/fic_unloading.png",
    "thunder/fic_url.png",
    "thunder/fic_video.png",
    "thunder/fic_videom3u.png",
    "thunder/fic_videom3u8.png",
    "thunder/fic_word.png",
    "thunder/fic_xunleibox.png",
    "thunder/fic_zip.png",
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
/// File-kind icon catalog (`pub` paths keep the embedded set addressable; a few
/// Thunder virtual/cloud folder icons are reserved for their future panels).
#[allow(dead_code)]
pub mod icon {
    pub const APP_ICON: &str = "app-icon.png";
    pub const EMPTY_RECYCLE_DARK: &str = "thunder/empty.recycle.dark.png";
    pub const EMPTY_RECYCLE_LIGHT: &str = "thunder/empty.recycle.light.png";
    pub const EMPTY_TASK_DOWNLOAD: &str = "thunder/empty.task.download.png";
    pub const FIC_APK: &str = "thunder/fic_apk.png";
    pub const FIC_BOOKCHM: &str = "thunder/fic_bookchm.png";
    pub const FIC_BOOKEPUB: &str = "thunder/fic_bookepub.png";
    pub const FIC_BOOKMOBI: &str = "thunder/fic_bookmobi.png";
    pub const FIC_BT: &str = "thunder/fic_bt.png";
    pub const FIC_BTFOLDER: &str = "thunder/fic_btfolder.png";
    pub const FIC_CAPTIONS: &str = "thunder/fic_captions.png";
    pub const FIC_CLOUDCOLLECTION: &str = "thunder/fic_cloudcollection.png";
    pub const FIC_CLOUDNOTES: &str = "thunder/fic_cloudnotes.png";
    pub const FIC_COLLECTION: &str = "thunder/fic_collection.png";
    pub const FIC_DECOMPRESSIONFOLDER: &str = "thunder/fic_decompressionfolder.png";
    pub const FIC_DLL: &str = "thunder/fic_dll.png";
    pub const FIC_DMG: &str = "thunder/fic_dmg.png";
    pub const FIC_DOCUMENT: &str = "thunder/fic_document.png";
    pub const FIC_EXCEL: &str = "thunder/fic_excel.png";
    pub const FIC_EXE: &str = "thunder/fic_exe.png";
    pub const FIC_FOLDER: &str = "thunder/fic_folder.png";
    pub const FIC_GIF: &str = "thunder/fic_gif.png";
    pub const FIC_HTML: &str = "thunder/fic_html.png";
    pub const FIC_IMAGE: &str = "thunder/fic_image.png";
    pub const FIC_INSURE: &str = "thunder/fic_insure.png";
    pub const FIC_IPA: &str = "thunder/fic_ipa.png";
    pub const FIC_IPSW: &str = "thunder/fic_ipsw.png";
    pub const FIC_ISO: &str = "thunder/fic_iso.png";
    pub const FIC_KEY: &str = "thunder/fic_key.png";
    pub const FIC_MAGNET: &str = "thunder/fic_magnet.png";
    pub const FIC_MUSIC: &str = "thunder/fic_music.png";
    pub const FIC_MYRESOURCES: &str = "thunder/fic_myresources.png";
    pub const FIC_NUMBERS: &str = "thunder/fic_numbers.png";
    pub const FIC_PAGES: &str = "thunder/fic_pages.png";
    pub const FIC_PDF: &str = "thunder/fic_pdf.png";
    pub const FIC_PKG: &str = "thunder/fic_pkg.png";
    pub const FIC_PPT: &str = "thunder/fic_ppt.png";
    pub const FIC_SMALLSTATION: &str = "thunder/fic_smallstation.png";
    pub const FIC_SMB: &str = "thunder/fic_smb.png";
    pub const FIC_TEXT: &str = "thunder/fic_text.png";
    pub const FIC_UNKNOWN: &str = "thunder/fic_unknown.png";
    pub const FIC_UNLOADING: &str = "thunder/fic_unloading.png";
    pub const FIC_URL: &str = "thunder/fic_url.png";
    pub const FIC_VIDEO: &str = "thunder/fic_video.png";
    pub const FIC_VIDEOM3U: &str = "thunder/fic_videom3u.png";
    pub const FIC_VIDEOM3U8: &str = "thunder/fic_videom3u8.png";
    pub const FIC_WORD: &str = "thunder/fic_word.png";
    pub const FIC_XUNLEIBOX: &str = "thunder/fic_xunleibox.png";
    pub const FIC_ZIP: &str = "thunder/fic_zip.png";
}


#[cfg(test)]
mod tests {
    use super::AppAssets;
    use gpui_kit::AssetSource;

    #[test]
    fn all_45_fic_icons_are_embedded() {
        let all = AppAssets.list("thunder/fic_").unwrap();
        let ours: Vec<_> = all
            .iter()
            .filter(|p| p.ends_with(".png") && !p.contains('@'))
            .collect();
        assert_eq!(ours.len(), 45, "expected all 45 fic_ PNGs: {ours:?}");
        for path in ours {
            assert!(
                AppAssets.load(path).unwrap().is_some(),
                "missing embedded bytes for {path}"
            );
        }
    }
}
