//! Files dropped on the main window (#2684, #2716, #3116): internet
//! shortcuts (`.url`, `.desktop` links) that name their address inside, lists
//! of addresses (`.txt`, `.ef2`, `.htm`, `.csv`) shown to check before they
//! are added, `.torrent` files and magnet links, and single links. The drop
//! is looked at beside the window ([`mdm_core::dropread`]); what it holds is
//! taken on a later frame, the way the original does.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use mdm_core::i18n::{self, fmt, t as tr};

use super::{Shell, data};

impl Shell {
    /// A file drop arrived over the window: look it over on a thread of its
    /// own, then take what it holds on a later frame.
    pub(crate) fn drop_paths(
        &mut self,
        paths: ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dropped: Vec<String> = paths
            .0
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if dropped.is_empty() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let (found, lists) = cx
                .background_executor()
                .spawn(async move {
                    let found = mdm_core::dropread::look_at_drop(dropped);
                    let lists: Vec<(String, mdm_core::transfer::ListRead)> = found
                        .lists
                        .iter()
                        .map(|path| {
                            (
                                path.clone(),
                                mdm_core::transfer::read_list(std::path::Path::new(path)),
                            )
                        })
                        .collect();
                    (found, lists)
                })
                .await;
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.take_drop(found, lists, window, cx);
            });
        })
        .detach();
    }

    /// What a drop was found to hold, taken: refused shortcuts say why, list
    /// files show their addresses to check, a single link or a torrent goes
    /// straight on, anything else says it has nothing to download.
    pub(crate) fn take_drop(
        &mut self,
        found: mdm_core::dropread::Found,
        lists: Vec<(String, mdm_core::transfer::ListRead)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = tr("Mister Download Manager");
        if !found.refused.is_empty() {
            window.push_notification(
                Notification::warning(found.refused.join("\n\n")).title(app),
                cx,
            );
        }
        let mut imported: Vec<mdm_core::transfer::Imported> = Vec::new();
        let mut sources: Vec<String> = Vec::new();
        for (path, read) in lists {
            let name = std::path::Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            match read {
                mdm_core::transfer::ListRead::Found(links) if links.is_empty() => {
                    window.push_notification(
                        Notification::info(fmt(
                            tr("No web addresses were found in {file}."),
                            &[("file", &i18n::isolate(&name))],
                        ))
                        .title(tr("Import")),
                        cx,
                    );
                }
                mdm_core::transfer::ListRead::Found(links) => {
                    imported.extend(links);
                    sources.push(name);
                }
                mdm_core::transfer::ListRead::TooBig(size) => {
                    window.push_notification(
                        Notification::info(fmt(
                            tr("{file} is too large to be a list of addresses ({size}). Import reads text files, web pages and .ef2 exports of up to {limit}."),
                            &[
                                ("file", &i18n::isolate(&name)),
                                ("size", &mdm_core::bytes(size)),
                                ("limit", &mdm_core::bytes(mdm_core::transfer::IMPORT_LIMIT)),
                            ],
                        ))
                        .title(tr("Import")),
                        cx,
                    );
                }
                mdm_core::transfer::ListRead::Failed(error) => {
                    window.push_notification(
                        Notification::error(fmt(
                            tr("The file could not be read: {error}"),
                            &[("error", &data(error))],
                        ))
                        .title(tr("Import")),
                        cx,
                    );
                }
            }
        }
        let (links, other): (Vec<String>, Vec<String>) = found
            .items
            .into_iter()
            .partition(|s| {
                url::Url::parse(s.trim()).is_ok_and(|u| mdm_engine::supported(&u))
            });
        if links.len() > 1 {
            imported.extend(links.iter().map(|url| mdm_core::transfer::Imported {
                url: url.trim().to_owned(),
                ..Default::default()
            }));
            sources.push(tr("Dropped links").to_owned());
        } else {
            for url in links {
                self.add_dropped_url(url.trim().to_owned(), window, cx);
            }
        }
        if !imported.is_empty() {
            let source = if sources.len() == 1 {
                Some(sources[0].clone())
            } else {
                Some(tr("Dropped links").to_owned())
            };
            self.open_import_links(imported, source, window, cx);
        }
        for s in other {
            if super::overlays::is_torrent_link(&s) {
                self.add_dropped_url(s, window, cx);
            } else {
                window.push_notification(
                    Notification::warning(fmt(
                        tr("Nothing to download in {item}: drop links, a .torrent file, or a list of addresses (.txt, .ef2)."),
                        &[("item", &i18n::isolate(&s))],
                    ))
                    .title(app),
                    cx,
                );
            }
        }
    }
}
