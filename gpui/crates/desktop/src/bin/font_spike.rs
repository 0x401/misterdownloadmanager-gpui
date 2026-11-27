//! Spike S2 (PLAN.md §4): does GPUI shape the languages Mister Download
//! Manager ships in?
//!
//! One window, one line per script MDM's catalogs use, then bidi mixing and a
//! size ramp. What to look at: no tofu boxes, Thai and Devanagari marks sit on
//! their base letters (not detached), Arabic joins and runs right to left, and
//! the Latin part of a mixed line stays readable inside the Arabic one.
//!
//! Run: `cargo run -p mdm-desktop --bin font_spike`

use gpui_kit::component::v_flex;
use gpui_kit::*;

const SAMPLES: &[(&str, &str)] = &[
    ("中文", "下载完成，正在校验文件完整性"),
    ("日本語", "ダウンロードが完了しました"),
    ("한국어", "다운로드가 완료되었습니다"),
    ("العربية", "تم تنزيل الملف بنجاح"),
    ("فارسی", "دانلود کامل شد"),
    ("ไทย", "ดาวน์โหลดเสร็จสมบูรณ์"),
    ("हिन्दी", "डाउनलोड पूरा हुआ"),
    ("বাংলা", "ডাউনলোড সম্পন্ন হয়েছে"),
    ("ខ្មែរ", "ការទាញយកបានបញ្ចប់"),
    ("Русский", "Загрузка завершена"),
    ("Ελληνικά", "Η λήψη ολοκληρώθηκε"),
];

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        cx.set_app_identity("com.misterdownloadmanager.spike", "Font spike");
        cx.activate(true);

        let bounds = Bounds::centered(None, size(px(940.), px(880.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_window, cx| cx.new(|_| Spike))
            .expect("could not open the spike window");
    });
}

struct Spike;

impl Render for Spike {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x16181d))
            .p_6()
            .gap_2()
            .child(div().text_size(px(16.)).child("S2 · 文字整形与字体回退"))
            .children(SAMPLES.iter().map(|(lang, text)| {
                h_row(lang, text.to_string())
            }))
            .child(div().h(px(1.)).my_2().bg(rgb(0xe3e5e9)))
            .child(div().text_size(px(13.)).child("双向混排"))
            .child(
                div()
                    .text_size(px(15.))
                    .child("ubuntu-24.04.iso — تم التنزيل بنجاح (1.2 GB)"),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .child("正在下载 ubuntu-24.04.iso إلى ~/Downloads"),
            )
            .child(div().h(px(1.)).my_2().bg(rgb(0xe3e5e9)))
            .child(div().text_size(px(13.)).child("字号阶 11 / 13 / 17 / 24"))
            .child(div().text_size(px(11.)).child("11 px · 3.2 MB/s · 剩 8 分 · 16 连接"))
            .child(div().text_size(px(13.)).child("13 px · 3.2 MB/s · 剩 8 分 · 16 连接"))
            .child(div().text_size(px(17.)).child("17 px · 3.2 MB/s · 剩 8 分 · 16 连接"))
            .child(div().text_size(px(24.)).child("24 px · 全部下载"))
            .child(div().text_size(px(13.)).child("符号：✓ ⏸ ▶ ⇅ ⚙ ⌘, ● ○"))
    }
}

/// One language: its name in Latin on the left, its own script on the right of
/// a fixed column so a missing glyph is obvious.
fn h_row(lang: &str, text: String) -> impl IntoElement {
    gpui_kit::component::h_flex()
        .gap_4()
        .items_center()
        .child(
            div()
                .w(px(96.))
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(rgb(0x8a909c))
                .child(lang.to_string()),
        )
        .child(div().text_size(px(17.)).child(text))
}
