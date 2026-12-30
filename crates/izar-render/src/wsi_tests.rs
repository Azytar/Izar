//! Drive the real presentation path only on a dedicated test display.
use super::*;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, CreateWindowAux, WindowClass};
use x11rb::xcb_ffi::XCBConnection;

#[test]
fn lost_surface_rebuilds_once_and_repaints_without_new_pty_output() {
    if std::env::var("IZAR_TEST_X11").as_deref() != Ok("1") {
        eprintln!("SKIP: X11 presentation test requires an isolated IZAR_TEST_X11=1 display");
        return;
    }
    let (connection, screen) = XCBConnection::connect(None).unwrap();
    let screen = &connection.setup().roots[screen];
    let window = connection.generate_id().unwrap();
    connection
        .create_window(
            screen.root_depth,
            window,
            screen.root,
            0,
            0,
            320,
            200,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &CreateWindowAux::new(),
        )
        .unwrap()
        .check()
        .unwrap();
    connection.map_window(window).unwrap().check().unwrap();
    // SAFETY: connection owns the window and outlives the renderer.
    let mut renderer = unsafe {
        Renderer::new(
            connection.get_raw_xcb_connection(),
            window,
            320,
            200,
            PresentMode::Fifo,
        )
    }
    .unwrap();
    let mut terminal = Terminal::new(16, 4).unwrap();
    let mut font = Font::load(None, 14.0).unwrap();
    terminal.process(b"\x1b[34mblue");
    let mut present = |renderer: &mut Renderer| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let t = renderer
                .render_with_timings(&mut terminal, &mut font, true, true)
                .unwrap();
            if !t.deferred {
                assert!(t.present_call.is_some());
                return;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    present(&mut renderer);
    assert!(!renderer.recreate_swapchain(320, 200, false).unwrap());
    for status in [
        vk::Result::ERROR_OUT_OF_DATE_KHR,
        vk::Result::ERROR_SURFACE_LOST_KHR,
    ] {
        // Inject the driver status only. Recovery, acquisition and presentation
        // all use the live XCB window and Vulkan device.
        let mut timings = RenderTimings::default();
        renderer
            .handle_surface_error(status, true, &mut timings)
            .unwrap();
        assert!(timings.deferred && timings.surface_rebuild.is_some());
        if status == vk::Result::ERROR_SURFACE_LOST_KHR {
            assert!(renderer.recover_surface(320, 200).is_err());
        }
        present(&mut renderer);
        assert!(!renderer.recovering_surface);
    }
    let mut timings = RenderTimings::default();
    renderer
        .handle_surface_error(vk::Result::SUBOPTIMAL_KHR, false, &mut timings)
        .unwrap();
    assert!(!timings.deferred);
    assert!(
        renderer
            .handle_surface_error(vk::Result::ERROR_DEVICE_LOST, false, &mut timings)
            .is_err()
    );
}
