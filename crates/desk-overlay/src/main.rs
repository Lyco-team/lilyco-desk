use tao::{
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

#[cfg(target_os = "linux")]
use gtk::prelude::GtkWindowExt;
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowExtUnix;
#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;

#[cfg(target_os = "windows")]
use tao::platform::windows::WindowBuilderExtWindows;

#[derive(Debug)]
enum UserEvent {
    DragWindow,
    CloseWindow,
    ToggleAlwaysOnTop,
    MoveDelta(i32, i32),
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // On Linux Wayland (KDE/GNOME), xdg-shell ignores client-side always-on-top.
    // When XWayland (DISPLAY) is available, prefer GDK_BACKEND=x11 so KWin/Mutter
    // honors EWMH _NET_WM_STATE_ABOVE + sticky across all workspaces.
    #[cfg(target_os = "linux")]
    if std::env::var_os("GDK_BACKEND").is_none() && std::env::var_os("DISPLAY").is_some() {
        std::env::set_var("GDK_BACKEND", "x11");
    }

    let url = std::env::var("DESK_OVERLAY_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:4896/?mode=overlay&op=char_002_amiya".to_string());

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let builder_win = WindowBuilder::new()
        .with_title("Lilyco Desk Pet")
        .with_inner_size(LogicalSize::new(340.0, 380.0))
        .with_position(LogicalPosition::new(1120.0, 520.0))
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_visible_on_all_workspaces(true)
        .with_resizable(true);

    #[cfg(target_os = "windows")]
    let builder_win = builder_win.with_skip_taskbar(true);

    let window = builder_win.build(&event_loop)?;

    #[cfg(target_os = "linux")]
    {
        let gtk_win = window.gtk_window();
        gtk_win.set_keep_above(true);
        gtk_win.stick();
        gtk_win.set_skip_taskbar_hint(true);
        gtk_win.set_skip_pager_hint(true);
    }

    let mut always_on_top = true;

    let builder = WebViewBuilder::new()
        .with_transparent(true)
        .with_url(&url)
        .with_ipc_handler(move |req| {
            let body = req.body().as_str();
            if body == "drag" {
                let _ = proxy.send_event(UserEvent::DragWindow);
            } else if body == "close" {
                let _ = proxy.send_event(UserEvent::CloseWindow);
            } else if body == "toggle-top" {
                let _ = proxy.send_event(UserEvent::ToggleAlwaysOnTop);
            } else if let Some(rest) = body.strip_prefix("move:") {
                let mut parts = rest.split(',');
                if let (Some(dx), Some(dy)) = (
                    parts.next().and_then(|s| s.parse::<i32>().ok()),
                    parts.next().and_then(|s| s.parse::<i32>().ok()),
                ) {
                    let _ = proxy.send_event(UserEvent::MoveDelta(dx, dy));
                }
            }
        });

    #[cfg(target_os = "linux")]
    let _webview = {
        let vbox = window
            .default_vbox()
            .ok_or("GTK default vbox unavailable on this Linux window")?;
        builder.build_gtk(vbox)?
    };

    #[cfg(not(target_os = "linux"))]
    let _webview = builder.build(&window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            Event::UserEvent(UserEvent::DragWindow) => {
                let _ = window.drag_window();
            }
            Event::UserEvent(UserEvent::CloseWindow) => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::ToggleAlwaysOnTop) => {
                always_on_top = !always_on_top;
                window.set_always_on_top(always_on_top);
                #[cfg(target_os = "linux")]
                window.gtk_window().set_keep_above(always_on_top);
            }
            Event::UserEvent(UserEvent::MoveDelta(dx, dy)) => {
                if let Ok(pos) = window.outer_position() {
                    let max_x = window
                        .current_monitor()
                        .map(|m| m.size().width as i32 - 340)
                        .unwrap_or(1400)
                        .max(0);
                    let next_x = (pos.x + dx).clamp(0, max_x);
                    let next_y = (pos.y + dy).max(0);
                    window.set_outer_position(PhysicalPosition::new(next_x, next_y));
                }
            }
            _ => {}
        }
    });
}
