use gpui_kit::*;

struct Hello;

impl Render for Hello {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_2xl()
            .child("Hello GPUI web")
    }
}

fn main() {
    #[cfg(target_family = "wasm")]
    gpui_kit::platform::web_init();
    let application = {
        #[cfg(target_family = "wasm")]
        {
            gpui_kit::platform::application_with_web_backend(
                gpui_kit::platform::WebBackendPreference::WebGl,
            )
        }
        #[cfg(not(target_family = "wasm"))]
        {
            gpui_kit::application()
        }
    };
    application.run(|cx| {
        gpui_kit::init(cx);
            // Browsers expose no system fonts; register one for the web spike.
            #[cfg(target_family = "wasm")]
            cx.text_system()
                .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
                    "../../assets/fonts/DejaVuSans.ttf"
                ))])
                .expect("font registration");
        gpui_kit::open_window(WindowOptions::default(), cx, |_window, cx| {
            cx.new(|_| Hello)
        })
        .detach_and_log_err(cx);
    });
}
