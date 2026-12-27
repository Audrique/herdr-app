use super::*;

#[gpui::test]
fn animated_images_advance_with_explicit_and_implicit_ids(cx: &mut TestAppContext) {
    use gpui::{
        Styled as _,
        http_client::{AsyncBody, FakeHttpClient, Response},
    };
    use image::{Delay, Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};
    use std::{sync::Arc, time::Duration};

    cx.update(herdr_shell::init);
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            encoder
                .encode_frame(Frame::from_parts(
                    RgbaImage::from_pixel(2, 2, Rgba(color)),
                    0,
                    0,
                    Delay::from_numer_denom_ms(20, 1),
                ))
                .unwrap();
        }
    }
    let (ready, waiting) = async_channel::unbounded::<()>();
    let client = FakeHttpClient::create(move |_| {
        let bytes = bytes.clone();
        let waiting = waiting.clone();
        async move {
            waiting.recv().await.unwrap();
            Ok(Response::builder()
                .status(200)
                .body(AsyncBody::from(bytes))
                .unwrap())
        }
    });
    cx.update(|cx| cx.set_http_client(client));
    let staged = Staged::new();
    for explicit in [false, true] {
        let runtime = ShellRuntime::new_isolated().unwrap();
        let url = format!("https://images.example/animation-{explicit}.gif");
        let source = format!(
            "import {{ View, image }} from 'gpui-kit'; export default class Demo extends View {{ render() {{ return image('{url}'){}.size(20); }} }}",
            if explicit { ".id('clip')" } else { "" }
        );
        std::fs::write(staged.path().join("main.js"), source).unwrap();
        let context = cx.add_empty_window();
        let application = context.update(|window, cx| {
            runtime
                .try_load(staged.path(), Policy::new(), window, cx)
                .unwrap()
        });
        struct AnimationRoot(gpui::Entity<herdr_shell::ShellRoot>);
        impl gpui::Render for AnimationRoot {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                self.0
                    .read(cx)
                    .content()
                    .clone()
                    .cached(gpui::StyleRefinement::default().size_full())
            }
        }
        // Load while inactive, then tick frames explicitly so the executor can park.
        context.deactivate_window();
        let root = context.update(|window, cx| {
            window.replace_root(cx, |_, _| AnimationRoot(application.clone()))
        });
        context.run_until_parked();
        // A cached subtree must keep its pending load across an unrelated parent draw.
        context.update(|_, cx| root.update(cx, |_, cx| cx.notify()));
        context.run_until_parked();
        ready.try_send(()).unwrap();
        context.run_until_parked();
        let resource = gpui::Resource::Uri(url.into());
        let still: Arc<gpui::RenderImage> = context.update(|_, cx| {
            cx.fetch_asset::<gpui::ImgResourceLoader>(&resource)
                .unwrap()
                .unwrap()
        });
        assert_eq!(still.frame_count(), 1);
        let data = context
            .update(|window, _| {
                window
                    .displayed_images()
                    .into_iter()
                    .find(|image| image.frame_count() == 2)
            })
            .unwrap();
        assert_eq!(
            data.as_bytes(0).unwrap().as_ptr(),
            still.as_bytes(0).unwrap().as_ptr()
        );
        let draw = |context: &mut gpui::VisualTestContext| {
            context.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        };
        // A paused image must keep frame zero even across a frame interval.
        // Active draws can take longer than the GIF delay on a loaded machine.
        assert!(!context.update(|window, _| window.is_window_active()));
        std::thread::sleep(Duration::from_millis(25));
        draw(context);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        assert!(!context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)));
        context.update(|window, cx| {
            window.replace_root(cx, |_, _| Empty);
            window.activate_window();
        });
        context.run_until_parked();
        context.update(|window, cx| {
            window.replace_root(cx, |_, _| AnimationRoot(application.clone()));
        });
        draw(context);
        assert!(context.update(|window, _| window.is_window_active()));
        assert_eq!(data.frame_count(), 2);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        std::thread::sleep(Duration::from_millis(25));
        draw(context);
        assert!(
            context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)),
            "the next animation frame must paint (explicit id: {explicit})"
        );
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        std::thread::sleep(Duration::from_millis(25));
        draw(context);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)));
        context.update(|window, cx| {
            window.replace_root(cx, |_, _| Empty);
        });
        context.deactivate_window();
    }
}
