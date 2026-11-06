//! The GPU probe behind `[PRES-014]`'s default: is there an adapter the engine could start on?
//!
//! Bevy's renderer panics when it finds none, so the app asks first and draws on the stub instead
//! (`[ARCH-031]`). The question is put as Bevy's own `WgpuSettings` put it by default: every backend
//! unless `WGPU_BACKEND` says otherwise, high performance, no surface yet. A software adapter
//! (`llvmpipe`) counts, since the engine does run on one, slowly.
//!
//! In a page this is the boot page's `navigator.gpu` check (task 4.4.2), so here it is native only.

/// The adapter found, as `"name (backend, device type)"`, or why there is none.
#[cfg(not(target_arch = "wasm32"))]
pub fn gpu_probe() -> Result<String, String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all()),
        ..wgpu::InstanceDescriptor::from_env_or_default()
    });
    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::from_env()
            .unwrap_or(wgpu::PowerPreference::HighPerformance),
        force_fallback_adapter: false,
        compatible_surface: None,
    };
    match bevy::tasks::block_on(instance.request_adapter(&options)) {
        Ok(adapter) => {
            let info = adapter.get_info();
            Ok(format!(
                "{} ({:?}, {:?})",
                info.name, info.backend, info.device_type
            ))
        }
        Err(error) => Err(format!("no GPU adapter: {error}")),
    }
}
