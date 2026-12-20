//! Embedded images: the Thunder-style interface's icons and the app icon.
//!
//! `AppAssets` serves our own files first and falls back to GPUI Kit's bundled
//! Lucide icons, so one asset source covers both the kit components and the
//! images this interface draws directly (`img("thunder/…")`).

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
    "thunder/createTask.download.path.png",
    "thunder/dialog.delete.png",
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
    "thunder/menu.item.batchTask.png",
    "thunder/menu.item.btTask.png",
    "thunder/menu.item.link.png",
    "thunder/row.clear.png",
    "thunder/row.folder.png",
    "thunder/row.open.png",
    "thunder/row.play.png",
    "thunder/row.play_light.png",
    "thunder/row.remove.png",
    "thunder/row.restore.png",
    "thunder/row.restore_light.png",
    "thunder/row.start.png",
    "thunder/row.stop.png",
    "thunder/row.trash.png",
    "thunder/row.trash_light.png",
    "thunder/sidebar.download.png",
    "thunder/sidebar.download_light.png",
    "thunder/sidebar.download_selected.png",
    "thunder/sidebar.settings.png",
    "thunder/sidebar.settings_light.png",
    "thunder/sidebar.skin.dark.png",
    "thunder/sidebar.skin.light_light.png",
    "thunder/toolbar.clear.png",
    "thunder/toolbar.clear_light.png",
    "thunder/toolbar.download.pause.png",
    "thunder/toolbar.download.pause_light.png",
    "thunder/toolbar.download.sort.png",
    "thunder/toolbar.download.sort_light.png",
    "thunder/toolbar.download.start.png",
    "thunder/toolbar.download.start_light.png",
    "thunder/toolbar.download.trash.png",
    "thunder/toolbar.filter.png",
    "thunder/toolbar.filter_light.png",
    "thunder/toolbar.newTask.png",
    "thunder/toolbar.search.png",
    "thunder/toolbar.search_light.png",
    "thunder/toast.success.png",
    "thunder/toast.failure.png",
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
    pub const CREATE_DOWNLOAD_PATH: &str = "thunder/createTask.download.path.png";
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
    pub const ROW_CLEAR: &str = "thunder/row.clear.png";
    pub const ROW_FOLDER: &str = "thunder/row.folder.png";
    pub const ROW_OPEN: &str = "thunder/row.open.png";
    pub const DIALOG_DELETE: &str = "thunder/dialog.delete.png";
    pub const TOAST_SUCCESS: &str = "thunder/toast.success.png";
    pub const TOAST_FAILURE: &str = "thunder/toast.failure.png";
    pub const ROW_PLAY: &str = "thunder/row.play.png";
    pub const ROW_PLAY_LIGHT: &str = "thunder/row.play_light.png";
    pub const ROW_REMOVE: &str = "thunder/row.remove.png";
    pub const ROW_RESTORE: &str = "thunder/row.restore.png";
    pub const ROW_RESTORE_LIGHT: &str = "thunder/row.restore_light.png";
    pub const ROW_START: &str = "thunder/row.start.png";
    pub const ROW_STOP: &str = "thunder/row.stop.png";
    pub const ROW_TRASH: &str = "thunder/row.trash.png";
    pub const ROW_TRASH_LIGHT: &str = "thunder/row.trash_light.png";
    pub const SIDEBAR_DOWNLOAD: &str = "thunder/sidebar.download.png";
    pub const SIDEBAR_DOWNLOAD_LIGHT: &str = "thunder/sidebar.download_light.png";
    pub const SIDEBAR_DOWNLOAD_SELECTED: &str = "thunder/sidebar.download_selected.png";
    pub const SIDEBAR_SETTINGS: &str = "thunder/sidebar.settings.png";
    pub const SIDEBAR_SETTINGS_LIGHT: &str = "thunder/sidebar.settings_light.png";
    pub const SIDEBAR_SKIN_DARK: &str = "thunder/sidebar.skin.dark.png";
    pub const SIDEBAR_SKIN_LIGHT_LIGHT: &str = "thunder/sidebar.skin.light_light.png";
    pub const MENU_ITEM_BATCH: &str = "thunder/menu.item.batchTask.png";
    pub const MENU_ITEM_BT: &str = "thunder/menu.item.btTask.png";
    pub const MENU_ITEM_LINK: &str = "thunder/menu.item.link.png";
    pub const TOOLBAR_CLEAR: &str = "thunder/toolbar.clear.png";
    pub const TOOLBAR_CLEAR_LIGHT: &str = "thunder/toolbar.clear_light.png";
    pub const TOOLBAR_DOWNLOAD_PAUSE: &str = "thunder/toolbar.download.pause.png";
    pub const TOOLBAR_DOWNLOAD_PAUSE_LIGHT: &str = "thunder/toolbar.download.pause_light.png";
    pub const TOOLBAR_DOWNLOAD_SORT: &str = "thunder/toolbar.download.sort.png";
    pub const TOOLBAR_DOWNLOAD_SORT_LIGHT: &str = "thunder/toolbar.download.sort_light.png";
    pub const TOOLBAR_DOWNLOAD_START: &str = "thunder/toolbar.download.start.png";
    pub const TOOLBAR_DOWNLOAD_START_LIGHT: &str = "thunder/toolbar.download.start_light.png";
    pub const TOOLBAR_DOWNLOAD_TRASH: &str = "thunder/toolbar.download.trash.png";
    pub const TOOLBAR_FILTER: &str = "thunder/toolbar.filter.png";
    pub const TOOLBAR_FILTER_LIGHT: &str = "thunder/toolbar.filter_light.png";
    pub const TOOLBAR_NEWTASK: &str = "thunder/toolbar.newTask.png";
    pub const TOOLBAR_SEARCH: &str = "thunder/toolbar.search.png";
    pub const TOOLBAR_SEARCH_LIGHT: &str = "thunder/toolbar.search_light.png";
}
