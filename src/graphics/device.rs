use crate::config::GpuPreference;
use crate::error::{Result, VeilError};
use crate::log_info;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIDevice1, IDXGIFactory6,
    DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
};
use windows::Win32::Media::MediaFoundation::{IMFDXGIDeviceManager, MFCreateDXGIDeviceManager};

pub struct GpuDevice {
    pub d3d_device: ID3D11Device,
    pub _d3d_context: ID3D11DeviceContext,
    pub dxgi_manager: IMFDXGIDeviceManager,
    pub adapter_name: String,
}

fn select_adapter(pref: GpuPreference) -> Option<IDXGIAdapter1> {
    let dxgi_pref = match pref {
        GpuPreference::Default => return None,
        GpuPreference::LowPower => DXGI_GPU_PREFERENCE_MINIMUM_POWER,
        GpuPreference::HighPerformance => DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
    };

    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory1().ok()?;
        factory.EnumAdapterByGpuPreference(0, dxgi_pref).ok()
    }
}

fn describe_adapter(device: &ID3D11Device) -> String {
    unsafe {
        let Ok(dxgi_dev) = device.cast::<IDXGIDevice>() else {
            return "Unknown Adapter".to_string();
        };
        let Ok(adapter) = dxgi_dev.GetAdapter() else {
            return "Unknown Adapter".to_string();
        };
        let Ok(desc) = adapter.GetDesc() else {
            return "Unknown Adapter".to_string();
        };
        let end = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        String::from_utf16_lossy(&desc.Description[..end])
    }
}

impl GpuDevice {
    pub fn new(pref: GpuPreference) -> Result<Self> {
        let adapter = select_adapter(pref);
        let driver_type = if adapter.is_some() {
            D3D_DRIVER_TYPE_UNKNOWN
        } else {
            D3D_DRIVER_TYPE_HARDWARE
        };

        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];

        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;

        unsafe {
            D3D11CreateDevice(
                adapter.as_ref().and_then(|a| a.cast().ok()).as_ref(),
                driver_type,
                None,
                flags,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| VeilError::D3D11("D3D11CreateDevice", e))?;
        }

        let d3d_device = device.ok_or_else(|| {
            VeilError::D3D11(
                "D3D11CreateDevice returned null device",
                windows::core::Error::empty(),
            )
        })?;
        let _d3d_context = context.ok_or_else(|| {
            VeilError::D3D11(
                "D3D11CreateDevice returned null context",
                windows::core::Error::empty(),
            )
        })?;

        unsafe {
            let mt: ID3D11Multithread = d3d_device
                .cast()
                .map_err(|e| VeilError::D3D11("cast<ID3D11Multithread>", e))?;
            let _ = mt.SetMultithreadProtected(true);
            if let Ok(dxgi1) = d3d_device.cast::<IDXGIDevice1>() {
                let _ = dxgi1.SetMaximumFrameLatency(1);
            }
        }

        let adapter_name = describe_adapter(&d3d_device);
        log_info!("Initialized D3D11 device on adapter: {}", adapter_name);

        let mut reset_token: u32 = 0;
        let mut dxgi_manager: Option<IMFDXGIDeviceManager> = None;
        unsafe {
            MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_manager)
                .map_err(|e| VeilError::MediaFoundation("MFCreateDXGIDeviceManager", e))?;
        }
        let dxgi_manager = dxgi_manager.ok_or_else(|| {
            VeilError::MediaFoundation(
                "MFCreateDXGIDeviceManager returned null",
                windows::core::Error::empty(),
            )
        })?;

        unsafe {
            dxgi_manager
                .ResetDevice(&d3d_device, reset_token)
                .map_err(|e| VeilError::MediaFoundation("IMFDXGIDeviceManager::ResetDevice", e))?;
        }

        Ok(Self {
            d3d_device,
            _d3d_context,
            dxgi_manager,
            adapter_name,
        })
    }
}
