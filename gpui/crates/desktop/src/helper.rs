//! The browser-native-messaging helper, sharing the desktop binary.
//!
//! Browsers start `misterdownloadmanager-gpui --nmhost` and speak the Native
//! Messaging protocol on stdin/stdout: each message is a little-endian u32
//! length followed by that many JSON bytes. A download message is turned into
//! one line on the app's IPC channel; the browser gets `{"ok": true}` back.
//! Everything else is declined politely, so the browser lets the page have it.

use std::io::{Read as _, Write as _};

use serde::Deserialize;

/// The file types our extension captures. It requires a non-empty string here
/// or it reports the host as "not installed".
const DEFAULT_AUTO_TYPES: &str = "00* 3DM 3DS 3GP 3MF 7Z AAB AAC ABC ACE AFDESIGN AFPHOTO AI AIF AIFF APE APK APKM APKS APPIMAGE APPX APPXBUNDLE ARJ ARROW ARW ASF AU AVI AVRO AZW AZW3 BAK BAM BIN BLEND BZ BZ2 C4D CAB CAF CBR CBZ CCD CHD CKPT CPIO CR2 CR3 CRAM CSO DAE DAT DCM DDS DEB DFF DIVX DJVU DMG DNG DOC DOCX DSF DWG DXF EPS EPUB EXE EXR F3D F4V FASTA FASTQ FB2 FBX FEATHER FIG FITS FLAC FLATPAK FQ GCODE GCZ GEM GGML GGUF GLB GLTF GPKG GRIB GRIB2 GZ GZIP H5 HDF5 HDR IGES IGS IMG INDD IPA ISO ISZ JAR JOBLIB JSONL KERAS KRA LAS LAZ LLAMAFILE LWO LZ LZ4 LZH LZMA M2T M2TS M2V M4A M4B M4V MA MAT MAX MB MBTILES MDF MDS MID MIDI MKA MKV MLMODEL MOBI MOV MP3 MP4 MPA MPE MPEG MPG MSI MSIX MSIXBUNDLE MSP MSU MTS MXF NC NDJSON NEF NEMO NII NPY NPZ NRG NSP NSZ NUPKG OBJ ODP ODS ODT OGG OGM OGV ONNX OPUS ORC ORF OTF OVA OVF PAK PARQUET PB PBF PDF PICKLE PK3 PK4 PKG PKL PLJ PLY POTX PPS PPSX PPT PPTX PSB PSD PT PTH QCOW QCOW2 QT R0* R1* R2* R3* R4* R5* R6* R7* R8* R9* RA RAF RAR RDS RM RMVB RPM RTF RUN RVZ RW2 SAFETENSORS SEA SF2 SFZ SHP SIT SITX SKETCH SKP SLDASM SLDPRT SNAP SQLITE SQLITE3 STEP STL STP TAR TBZ TBZ2 TFLITE TGA TGZ TIF TIFF TLZ TORRENT TTA TTC TTF TXZ TZST UNITYPACKAGE USD USDA USDC USDZ VDB VDI VHD VHDX VMDK VOB VPK VSIX WAV WBFS WEBM WHL WIM WMA WMV WRL WTV WUA WV X3D XAPK XCF XCI XLS XLSB XLSM XLSX XZ Z Z0* ZIP ZIPX ZPR ZST ZTL";

/// What the extension sends for a plain download. Unknown fields are ignored.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Message {
    url: String,
    referrer: Option<String>,
    filename: Option<String>,
    /// The browser's `Cookie` header for this download.
    cookies: Option<String>,
    /// The browser's full cookie jar, for yt-dlp on other subdomains.
    #[serde(alias = "cookieJar")]
    cookie_jar: Option<serde_json::Value>,
    /// The address after redirects, when it differs from `url`.
    #[serde(alias = "finalUrl")]
    final_url: Option<String>,
    /// A form POST body, when the browser captured one.
    post: Option<String>,
    /// The proxy/PAC the browser used for this address.
    proxy: Option<String>,
    #[serde(alias = "proxyPac")]
    proxy_pac: Option<String>,
    /// Sent by the browser's download interception, for diagnostics.
    mime: Option<String>,
    size: Option<u64>,
    /// A right-click "Download with MDM" is never filtered by the extension.
    explicit: bool,
    /// Only asking for rules / saying hello: nothing for us to download.
    rules: bool,
    hello: bool,
    /// "Open the download-video window": it carries a page url too, but is
    /// not a file download. Never hand it to the plain download path.
    video: bool,
    /// Popup / quality-menu questions are passed through to the app untouched.
    recent: Option<serde_json::Value>,
    #[serde(alias = "downloadAct")]
    recent_act: Option<serde_json::Value>,
    #[serde(alias = "videoLookup")]
    video_lookup: Option<serde_json::Value>,
    #[serde(alias = "videoPoll")]
    video_poll: Option<serde_json::Value>,
    #[serde(alias = "videoPick")]
    video_pick: Option<serde_json::Value>,
    open: Option<bool>,
    #[serde(alias = "openOptions")]
    open_options: Option<serde_json::Value>,
    #[serde(alias = "showDownload")]
    show_download: Option<String>,
    #[serde(alias = "showSite")]
    show_site: Option<String>,
    #[serde(alias = "hideSite")]
    hide_site: Option<String>,
    panel: Option<serde_json::Value>,
    #[serde(alias = "excludeSite")]
    exclude_site: Option<String>,
    #[serde(alias = "includeSite")]
    include_site: Option<String>,
    links: Vec<String>,
    #[serde(alias = "linksPart")]
    links_part: Option<serde_json::Value>,
    /// A download the extension left to the browser, for our diagnostic log.
    declined: Option<serde_json::Value>,
    /// The browser's private window: not kept unless the app says so.
    private: bool,
    /// The extension's version, stamped on every message.
    #[serde(default)]
    v: Option<String>,
    /// `navigator.userAgent`, used to name the browser that contacted us.
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    brands: Vec<String>,
}

impl Message {
    fn browser(&self) -> Option<&'static str> {
        let ua = self.user_agent.as_deref().unwrap_or_default();
        let brands = self.brands.join(" ");
        let text = format!("{ua} {brands}");
        [
            ("Edg/", "Microsoft Edge"),
            ("OPR/", "Opera"),
            ("Brave", "Brave"),
            ("Vivaldi", "Vivaldi"),
            ("Firefox/", "Mozilla Firefox"),
            ("Chrome/", "Google Chrome"),
        ]
        .into_iter()
        .find(|(needle, _)| text.contains(needle))
        .map(|(_, name)| name)
    }
}

impl Message {
    fn is_download(&self) -> bool {
        !self.url.is_empty() && !self.rules && !self.hello && !self.video && !self.is_question()
    }

    /// Popup / quality-menu questions go to the app; only `rules` / `hello`
    /// are answered here.
    fn is_question(&self) -> bool {
        self.recent.is_some()
            || self.recent_act.is_some()
            || self.video_lookup.is_some()
            || self.video_poll.is_some()
            || self.video_pick.is_some()
            || self.open.unwrap_or(false)
            || self.open_options.is_some()
            || self.show_download.is_some()
            || self.show_site.is_some()
            || self.hide_site.is_some()
            || self.panel.is_some()
            || self.exclude_site.is_some()
            || self.include_site.is_some()
            || !self.links.is_empty()
    }

    /// Forward a question in the field names the app's IPC expects. The
    /// extension's own names are kept wherever they already match, so this is
    /// only the few places the two ends spell a field differently.
    fn question_line(&self) -> Option<String> {
        let mut body = serde_json::Map::new();
        if let Some(v) = &self.recent {
            body.insert("recent".into(), v.clone());
        }
        if let Some(v) = &self.recent_act {
            body.insert("recent_act".into(), v.clone());
        }
        if let Some(v) = &self.video_lookup {
            // The extension sends cookies at the top level; the app's
            // VideoLookup expects them alongside the page and stream.
            let mut lookup = v.clone();
            if let Some(obj) = lookup.as_object_mut() {
                if let Some(cookies) = &self.cookies {
                    obj.insert("cookies".into(), serde_json::json!(cookies));
                }
                if let Some(jar) = &self.cookie_jar {
                    obj.insert("cookieJar".into(), jar.clone());
                }
            }
            body.insert("video_lookup".into(), lookup);
        }
        if let Some(v) = &self.video_pick {
            body.insert("video_pick".into(), v.clone());
        }
        if let Some(v) = &self.video_poll {
            // The extension sends `{token}`; the app expects the bare token.
            let token = v.get("token").and_then(|t| t.as_str()).unwrap_or_default();
            body.insert("video_poll".into(), serde_json::json!(token));
        }
        if self.open.unwrap_or(false) {
            body.insert("open".into(), serde_json::json!(true));
        }
        if let Some(v) = &self.open_options {
            body.insert("open_options".into(), v.clone());
        }
        if let Some(v) = &self.show_download {
            body.insert("show_download".into(), serde_json::json!(v));
        }
        if let Some(v) = &self.show_site {
            body.insert("show_site".into(), serde_json::json!(v));
        }
        if let Some(v) = &self.hide_site {
            body.insert("hide_site".into(), serde_json::json!(v));
        }
        if let Some(v) = &self.panel {
            body.insert("panel".into(), v.clone());
            // The panel question names the page at the top level; the app
            // needs it to decide whether this site's button should show.
            if !self.url.is_empty() {
                body.insert("url".into(), serde_json::json!(self.url));
            }
        }
        if let Some(v) = &self.exclude_site {
            body.insert("exclude_site".into(), serde_json::json!(v));
        }
        if let Some(v) = &self.include_site {
            body.insert("include_site".into(), serde_json::json!(v));
        }
        if !self.links.is_empty() {
            body.insert("links".into(), serde_json::json!(self.links));
        }
        if let Some(v) = &self.links_part {
            body.insert("links_part".into(), v.clone());
        }
        if body.is_empty() {
            return None;
        }
        Some(serde_json::Value::Object(body).to_string())
    }
}

/// Read exactly `len` bytes from stdin.
fn read_exact(len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; len];
    let mut filled = 0;
    while filled < len {
        match std::io::stdin().read(&mut buf[filled..]) {
            Ok(0) => return None,
            Ok(n) => filled += n,
            Err(_) => return None,
        }
    }
    Some(buf)
}

/// Write one Native Messaging reply: u32 LE length + JSON bytes.
fn reply(value: serde_json::Value) {
    let bytes = serde_json::to_vec(&value).unwrap_or_else(|_| br#"{"ok":false}"#.to_vec());
    let len = (bytes.len() as u32).to_le_bytes();
    let mut out = std::io::stdout();
    if out.write_all(&len).is_ok() && out.write_all(&bytes).is_ok() {
        let _ = out.flush();
    }
}

/// Build the download message for the app, keeping the extension's own field
/// names and spelling so nothing has to be translated at either end.
fn download_line(message: &Message) -> String {
    let mut body = serde_json::Map::new();
    body.insert("url".into(), serde_json::json!(message.url));
    if message.private {
        body.insert("private".into(), serde_json::json!(true));
    }
    for (key, value) in [
        ("referer", message.referrer.as_ref()),
        ("name", message.filename.as_ref()),
        ("cookies", message.cookies.as_ref()),
        ("final_url", message.final_url.as_ref()),
        ("post", message.post.as_ref()),
        ("proxy", message.proxy.as_ref()),
        ("proxy_pac", message.proxy_pac.as_ref()),
    ] {
        if let Some(value) = value {
            body.insert(key.into(), serde_json::json!(value));
        }
    }
    serde_json::Value::Object(body).to_string()
}

/// Serve messages until the browser closes stdin. Returns the number of
/// downloads handed to the app; the CLI prints it for the registration check.
pub fn serve() -> usize {
    mdm_core::extension_seen::note("helper started");
    let mut delivered = 0;
    loop {
        let mut head = [0u8; 4];
        match std::io::stdin().read_exact(&mut head) {
            Ok(()) => {}
            // Clean end of stream: the browser closed the port.
            Err(_) => break,
        }
        let len = u32::from_le_bytes(head) as usize;
        // A runaway length would allocate unbounded memory; 1 MB matches the
        // original host's own limit.
        if len == 0 || len > 1024 * 1024 {
            break;
        }
        let Some(bytes) = read_exact(len) else {
            break;
        };
        let message = match serde_json::from_slice::<Message>(&bytes) {
            Ok(message) => message,
            Err(e) => {
                mdm_core::extension_seen::note(&format!("bad message: {e}"));
                reply(serde_json::json!({ "ok": false, "why": "bad-message" }));
                continue;
            }
        };
        mdm_core::extension_seen::note(&format!(
            "message: hello={} rules={} url={:?} browser={:?}",
            message.hello,
            message.rules,
            message.url,
            message.browser()
        ));
        // Which message became a task: keep one line per message so a hover
        // that creates a download can be told apart from a real click.
        let kind = if message.rules { "rules" }
            else if message.hello { "hello" }
            else if message.video { "video" }
            else if message.video_lookup.is_some() { "video-lookup" }
            else if message.video_poll.is_some() { "video-poll" }
            else if message.video_pick.is_some() { "video-pick" }
            else if message.recent.is_some() { "recent" }
            else if message.recent_act.is_some() { "recent-act" }
            else if !message.links.is_empty() { "links" }
            else if message.declined.is_some() { "declined" }
            else if !message.url.is_empty() { "download" }
            else { "other" };
        mdm_core::extension_seen::trace(&format!(
            "{} url={:?} name={:?} mime={:?} size={:?}",
            kind, message.url, message.filename, message.mime, message.size
        ));
        if message.open.unwrap_or(false) {
            // "Open Mister Download Manager": wake the running window, or
            // start the app when none is running. Wake goes through the
            // single-instance socket, whose owner calls activate(true).
            let woken = crate::single_instance::wake();
            if !woken {
                mdm_core::browser_ipc::start_app();
            }
            reply(serde_json::json!({ "ok": true }));
            continue;
        }
        if message.video {
            // The extension wants the video's own download window. We have no
            // separate one: its quality menu (video_lookup) is the way to add
            // a video. Never treat this page url as a file to download.
            reply(serde_json::json!({ "ok": false, "why": "use-window" }));
            continue;
        }
        if let Some(declined) = &message.declined {
            mdm_core::extension_seen::note(&format!("declined: {declined}"));
            reply(serde_json::json!({ "ok": true }));
            continue;
        }
        if message.is_question() {
            // The popup / quality menu asks the app a question. Pass it
            // through unchanged apart from the few renamed fields, and hand
            // the app's JSON answer straight back to the extension.
            if let Some(line) = message.question_line() {
                let answer = mdm_core::browser_ipc::deliver_or_start_line_reply(&line);
                match answer {
                    Some(text) => reply(serde_json::from_str::<serde_json::Value>(&text)
                        .unwrap_or_else(|_| serde_json::json!({ "ok": false, "why": text }))),
                    None => reply(serde_json::json!({ "ok": false, "why": "not-running" })),
                }
            } else {
                reply(serde_json::json!({ "ok": false, "why": "refused" }));
            }
            continue;
        }
        if !message.is_download() {
            // The extension is installed in the browser that started us:
            // note it, so the settings page can show a real detection.
            mdm_core::extension_seen::mark(
                message.browser(),
                message.v.as_deref(),
            );
            // `rules` / `hello`: the extension treats a reply without a
            // `types` string as "the app isn't installed" and opens its help
            // page. Say what we capture and which extras we really support.
            // Read the settings file so the popup sees the same excluded
            // sites the app uses, including ones set from this very button.
            let settings = mdm_core::settings::load().unwrap_or_default();
            let excluded = settings.excluded_sites.clone();
            // The list Options → File types holds, not the built-in one: the
            // extension starts by itself only what it names.
            let types = if settings.auto_types.trim().is_empty() {
                DEFAULT_AUTO_TYPES.to_owned()
            } else {
                settings.auto_types.clone()
            };
            reply(serde_json::json!({
                "ok": true,
                "version": env!("CARGO_PKG_VERSION"),
                "types": types,
                "capture": true,
                "opened": true,
                "torrents": false,
                "videoLookup": true,
                "excludedSites": excluded,
                "excludedAddresses": settings.excluded_addresses.clone(),
                "minKb": settings.capture_min_kb,
            }));
            continue;
        }
        let ok = mdm_core::browser_ipc::deliver_or_start_line(&download_line(&message));
        if ok {
            delivered += 1;
        }
        reply(serde_json::json!({
            "ok": ok,
            // The extension asks for the app version on `hello`; giving one
            // keeps it from nagging about an update.
            "version": env!("CARGO_PKG_VERSION"),
        }));
    }
    delivered
}
