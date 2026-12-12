use crate::error::{Result, VeilError};
use crate::graphics::device::GpuDevice;
use crate::log_info;
use windows::core::Interface;
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

pub struct DCompCompositor {
    dcomp_device: IDCompositionDevice,
    target: IDCompositionTarget,
    visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
}

impl DCompCompositor {
    pub fn new(gpu: &GpuDevice, wallpaper_hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let dxgi_device: IDXGIDevice = gpu
            .d3d_device
            .cast()
            .map_err(|e| VeilError::D3D11("cast<IDXGIDevice>", e))?;

        let adapter = unsafe { dxgi_device.GetAdapter() }
            .map_err(|e| VeilError::D3D11("IDXGIDevice::GetAdapter", e))?;
        let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }
            .map_err(|e| VeilError::D3D11("IDXGIAdapter::GetParent<IDXGIFactory2>", e))?;

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: 0,
        };

        let swap_chain =
            unsafe { factory.CreateSwapChainForComposition(&gpu.d3d_device, &desc, None) }
                .map_err(|e| VeilError::D3D11("CreateSwapChainForComposition", e))?;

        let dcomp_device: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device) }
            .map_err(|e| VeilError::D3D11("DCompositionCreateDevice", e))?;

        let target = unsafe { dcomp_device.CreateTargetForHwnd(wallpaper_hwnd, true) }
            .map_err(|e| VeilError::D3D11("CreateTargetForHwnd", e))?;

        let visual = unsafe { dcomp_device.CreateVisual() }
            .map_err(|e| VeilError::D3D11("CreateVisual", e))?;

        unsafe {
            target
                .SetRoot(&visual)
                .map_err(|e| VeilError::D3D11("IDCompositionTarget::SetRoot", e))?;
            visual
                .SetContent(&swap_chain)
                .map_err(|e| VeilError::D3D11("IDCompositionVisual::SetContent(swapchain)", e))?;
            dcomp_device
                .Commit()
                .map_err(|e| VeilError::D3D11("IDCompositionDevice::Commit", e))?;
        }

        log_info!(
            "DirectComposition + 2-buf FLIP_DISCARD swapchain ({}x{}) bound to hwnd={:?}",
            desc.Width,
            desc.Height,
            wallpaper_hwnd
        );

        Ok(Self {
            dcomp_device,
            target,
            visual,
            swap_chain,
        })
    }

    pub fn swap_chain(&self) -> IDXGISwapChain1 {
        self.swap_chain.clone()
    }

    pub fn rebind_hwnd(&mut self, new_hwnd: HWND) -> Result<()> {
        let target = unsafe { self.dcomp_device.CreateTargetForHwnd(new_hwnd, true) }
            .map_err(|e| VeilError::D3D11("CreateTargetForHwnd(rebind)", e))?;
        unsafe {
            target
                .SetRoot(&self.visual)
                .map_err(|e| VeilError::D3D11("SetRoot(rebind)", e))?;
            self.dcomp_device
                .Commit()
                .map_err(|e| VeilError::D3D11("Commit(rebind)", e))?;
        }
        self.target = target;
        log_info!("Rebound DirectComposition target to hwnd={:?}", new_hwnd);
        Ok(())
    }
}
