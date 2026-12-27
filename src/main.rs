#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod app;
mod config;
mod style;
mod worker;
use eframe::egui;
fn main() -> eframe::Result {
    if let Some(code) = redgit::actions::rebase_helper() {
        std::process::exit(code)
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(concat!("RedGit v", env!("CARGO_PKG_VERSION")))
        .with_inner_size([1280., 720.])
        .with_min_inner_size([900., 540.])
        .with_decorations(false)
        .with_transparent(false);
    if let Ok(pic) = image::load_from_memory(include_bytes!("../assets/RedGit.ico")) {
        let rgba = pic.into_rgba8();
        let (width, height) = rgba.dimensions();
        viewport = viewport.with_icon(egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        });
    }
    let mut wgpu_setup = eframe::egui_wgpu::WgpuSetupCreateNew {
        power_preference: eframe::wgpu::PowerPreference::LowPower,
        ..Default::default()
    };
    #[cfg(target_os = "windows")]
    {
        wgpu_setup.instance_descriptor.backends =
            eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::VULKAN;
    }
    let wgpu_options = eframe::egui_wgpu::WgpuConfiguration {
        present_mode: eframe::wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: Some(1),
        wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(wgpu_setup),
        ..Default::default()
    };
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        vsync: true,
        multisampling: 0,
        persist_window: false,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "RedGit",
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(cc)
                && let raw_window_handle::RawWindowHandle::Win32(win) = handle.as_raw()
            {
                use windows_sys::Win32::Graphics::Dwm::{
                    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
                };
                let corners = DWMWCP_ROUND;
                // SAFETY: the native window is live throughout the callback. DWM
                // reads one i32 synchronously; older Windows may ignore it.
                unsafe {
                    DwmSetWindowAttribute(
                        win.hwnd.get() as _,
                        DWMWA_WINDOW_CORNER_PREFERENCE as _,
                        std::ptr::from_ref(&corners).cast(),
                        std::mem::size_of_val(&corners) as u32,
                    );
                }
            }
            Ok(Box::new(app::App::new(&cc.egui_ctx)))
        }),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn wgpu_has_compiled_backend() {
        let backends = eframe::wgpu::Instance::enabled_backend_features();
        #[cfg(target_os = "windows")]
        assert!(
            backends.contains(eframe::wgpu::Backends::DX12),
            "DX12 backend must be compiled in for Windows, got {backends:?}"
        );
        assert!(
            !backends.is_empty(),
            "At least one wgpu backend must be enabled"
        );
    }
}
