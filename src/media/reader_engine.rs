use crate::config::FitMode;
use crate::desktop::compute_pixel_rects;
use crate::error::{Result, VeilError};
use crate::graphics::device::GpuDevice;
use crate::{log_error, log_info, log_warn};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, HSTRING, PROPVARIANT};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
    ID3D11VideoProcessorOutputView, D3D11_VIDEO_COLOR, D3D11_VIDEO_COLOR_0,
    D3D11_VIDEO_COLOR_RGBA, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_RATIONAL};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice3, IDXGISwapChain1, DXGI_PRESENT};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaType, IMFSample, IMFSourceReader,
    MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video,
    MFShutdown, MFStartup, MFVideoArea, MFVideoFormat_NV12, MF_LOW_LATENCY, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_PD_DURATION,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_D3D_MANAGER,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_VEIL_MEDIA_EVENT: u32 = WM_APP + 1;

const HIBERNATE_GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default)]
pub struct MediaTelemetry {
    pub video_width: u32,
    pub video_height: u32,
    pub current_time: f64,
    pub duration: f64,
    pub ready: bool,
    pub hibernated: bool,
    pub frame_count: u64,
    pub startup_ms: Option<u128>,
    pub last_error: Option<String>,
}

pub struct RenderTargetSpec {
    pub swap_chain: IDXGISwapChain1,
    pub width: i32,
    pub height: i32,
    pub fit_mode: FitMode,
    pub occluded: bool,
}

struct ControlState {
    video_path: Option<PathBuf>,
    paused: bool,
    fit_modes: Vec<FitMode>,
    target_sizes: Vec<(i32, i32)>,
    output_occluded: Vec<bool>,
    reload_seq: u64,
    resize_seq: u64,
    layout_seq: u64,
    shutdown: bool,
}

struct SharedState {
    control: ControlState,
    telemetry: MediaTelemetry,
}

struct SendCom<T>(T);
// SAFETY: D3D11 device/context (with ID3D11Multithread enabled), IMFDXGIDeviceManager,
// and IDXGISwapChain1 are free-threaded / MTA-safe COM objects transferred to the dedicated player thread.
unsafe impl<T> Send for SendCom<T> {}

pub struct ReaderVideoEngine {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl ReaderVideoEngine {
    pub fn new(
        gpu: &GpuDevice,
        targets: Vec<RenderTargetSpec>,
        host_hwnd: HWND,
        initial_paused: bool,
        start_instant: Instant,
    ) -> Result<Self> {
        if targets.is_empty() {
            return Err(VeilError::Config(
                "ReaderVideoEngine requires at least one render target".into(),
            ));
        }

        let mut swap_chains = Vec::with_capacity(targets.len());
        let mut fit_modes = Vec::with_capacity(targets.len());
        let mut target_sizes = Vec::with_capacity(targets.len());
        let mut output_occluded = Vec::with_capacity(targets.len());
        for t in targets {
            swap_chains.push(t.swap_chain);
            fit_modes.push(t.fit_mode);
            target_sizes.push((t.width.max(1), t.height.max(1)));
            output_occluded.push(t.occluded);
        }

        let shared = Arc::new((
            Mutex::new(SharedState {
                control: ControlState {
                    video_path: None,
                    paused: initial_paused,
                    fit_modes,
                    target_sizes,
                    output_occluded,
                    reload_seq: 0,
                    resize_seq: 0,
                    layout_seq: 0,
                    shutdown: false,
                },
                telemetry: MediaTelemetry::default(),
            }),
            Condvar::new(),
        ));

        let worker_shared = Arc::clone(&shared);
        let d3d_device = SendCom(gpu.d3d_device.clone());
        let d3d_context = SendCom(gpu._d3d_context.clone());
        let dxgi_manager = SendCom(gpu.dxgi_manager.clone());
        let swap_chains = SendCom(swap_chains);
        let host_raw = host_hwnd.0 as isize;

        let worker = thread::Builder::new()
            .name("veil-player".to_string())
            .spawn(move || {
                let d3d_device = d3d_device;
                let d3d_context = d3d_context;
                let dxgi_manager = dxgi_manager;
                let swap_chains = swap_chains;
                player_thread_main(
                    worker_shared,
                    d3d_device.0,
                    d3d_context.0,
                    dxgi_manager.0,
                    swap_chains.0,
                    host_raw,
                    start_instant,
                );
            })?;

        log_info!("Bare-metal IMFSourceReader + ID3D11VideoProcessor engine started");
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }

    pub fn load_file(&mut self, path: &Path) -> Result<()> {
        if !path.is_file() {
            return Err(VeilError::VideoNotFound(path.to_path_buf()));
        }
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().expect("shared state mutex poisoned");
        st.control.video_path = Some(path.to_path_buf());
        st.control.reload_seq = st.control.reload_seq.wrapping_add(1);
        st.telemetry.last_error = None;
        st.telemetry.ready = false;
        st.telemetry.hibernated = false;
        cvar.notify_all();
        log_info!("Queued media source: {}", path.display());
        Ok(())
    }

    pub fn set_paused(&self, paused: bool) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().expect("shared state mutex poisoned");
        if st.control.paused != paused {
            st.control.paused = paused;
            cvar.notify_all();
        }
    }

    pub fn set_fit_mode(&self, fit_mode: FitMode) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().expect("shared state mutex poisoned");
        let mut changed = false;
        for f in &mut st.control.fit_modes {
            if *f != fit_mode {
                *f = fit_mode;
                changed = true;
            }
        }
        if changed {
            st.control.layout_seq = st.control.layout_seq.wrapping_add(1);
            cvar.notify_all();
        }
    }

    pub fn set_output_occluded(&self, output_idx: usize, occluded: bool) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().expect("shared state mutex poisoned");
        if let Some(slot) = st.control.output_occluded.get_mut(output_idx) {
            if *slot != occluded {
                *slot = occluded;
                if !occluded {
                    cvar.notify_all();
                }
            }
        }
    }

    pub fn set_target_size(&self, output_idx: usize, width: i32, height: i32) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().expect("shared state mutex poisoned");
        let next = (width.max(1), height.max(1));
        if let Some(slot) = st.control.target_sizes.get_mut(output_idx) {
            if *slot != next {
                *slot = next;
                st.control.resize_seq = st.control.resize_seq.wrapping_add(1);
                cvar.notify_all();
            }
        }
    }

    pub fn telemetry(&self) -> MediaTelemetry {
        let (lock, _) = &*self.shared;
        lock.lock()
            .expect("shared state mutex poisoned")
            .telemetry
            .clone()
    }

    pub fn shutdown(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.control.shutdown = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ReaderVideoEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn post_media_notify(host_raw: isize) {
    let hwnd = HWND(host_raw as *mut core::ffi::c_void);
    unsafe {
        let _ = PostMessageW(hwnd, WM_VEIL_MEDIA_EVENT, WPARAM(0), LPARAM(0));
    }
}

struct OpenedSource {
    reader: IMFSourceReader,
    tex_w: u32,
    tex_h: u32,
    aperture: RECT,
    duration_sec: f64,
}

struct VideoPipeline {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    vp_enum: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
    out_view: ID3D11VideoProcessorOutputView,
    output_size: (u32, u32),
}

impl VideoPipeline {
    fn new(
        d3d_device: &ID3D11Device,
        d3d_context: &ID3D11DeviceContext,
        swap_chain: &IDXGISwapChain1,
        input_size: (u32, u32),
        output_size: (u32, u32),
        aperture: RECT,
        fit_mode: FitMode,
    ) -> Result<Self> {
        let video_device: ID3D11VideoDevice = d3d_device
            .cast()
            .map_err(|e| VeilError::D3D11("cast<ID3D11VideoDevice>", e))?;
        let video_context: ID3D11VideoContext = d3d_context
            .cast()
            .map_err(|e| VeilError::D3D11("cast<ID3D11VideoContext>", e))?;

        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: 60,
                Denominator: 1,
            },
            InputWidth: input_size.0.max(1),
            InputHeight: input_size.1.max(1),
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: 60,
                Denominator: 1,
            },
            OutputWidth: output_size.0.max(1),
            OutputHeight: output_size.1.max(1),
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };

        let vp_enum = unsafe { video_device.CreateVideoProcessorEnumerator(&desc) }
            .map_err(|e| VeilError::D3D11("CreateVideoProcessorEnumerator", e))?;
        let vp = unsafe { video_device.CreateVideoProcessor(&vp_enum, 0) }
            .map_err(|e| VeilError::D3D11("CreateVideoProcessor", e))?;

        let backbuf: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0) }
            .map_err(|e| VeilError::D3D11("IDXGISwapChain1::GetBuffer(0)", e))?;
        let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut out_view: Option<ID3D11VideoProcessorOutputView> = None;
        unsafe {
            video_device
                .CreateVideoProcessorOutputView(&backbuf, &vp_enum, &out_desc, Some(&mut out_view))
                .map_err(|e| VeilError::D3D11("CreateVideoProcessorOutputView", e))?;
        }
        let out_view = out_view.ok_or_else(|| {
            VeilError::D3D11(
                "CreateVideoProcessorOutputView returned null",
                windows::core::Error::empty(),
            )
        })?;

        let pipeline = Self {
            video_device,
            video_context,
            vp_enum,
            vp,
            out_view,
            output_size,
        };
        pipeline.configure_layout(aperture, fit_mode);
        Ok(pipeline)
    }

    fn configure_layout(&self, aperture: RECT, fit_mode: FitMode) {
        let out_w = self.output_size.0.max(1) as i32;
        let out_h = self.output_size.1.max(1) as i32;
        let ap_h = aperture.bottom - aperture.top;

        // Input NV12: studio range (16..235), BT.709 for HD/4K (>=720p) or BT.601 for SD
        let ycbcr_matrix = if ap_h >= 720 { 1u32 << 2 } else { 0u32 };
        let in_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: ycbcr_matrix | (1u32 << 4),
        };
        // Output BGRA: full range RGB (0..255)
        let out_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: 2u32 << 4,
        };

        let bg = D3D11_VIDEO_COLOR {
            Anonymous: D3D11_VIDEO_COLOR_0 {
                RGBA: D3D11_VIDEO_COLOR_RGBA {
                    R: 0.0,
                    G: 0.0,
                    B: 0.0,
                    A: 1.0,
                },
            },
        };

        let (src_rect, dst_rect) = compute_pixel_rects(aperture, out_w, out_h, fit_mode);
        let full_target = RECT {
            left: 0,
            top: 0,
            right: out_w,
            bottom: out_h,
        };

        unsafe {
            // Avoid extra Intel/vendor driver denoise/sharpen/ACE intermediate textures in UMA RAM
            self.video_context
                .VideoProcessorSetStreamAutoProcessingMode(&self.vp, 0, false);
            self.video_context
                .VideoProcessorSetStreamColorSpace(&self.vp, 0, &in_cs);
            self.video_context
                .VideoProcessorSetOutputColorSpace(&self.vp, &out_cs);
            self.video_context
                .VideoProcessorSetOutputBackgroundColor(&self.vp, false, &bg);
            self.video_context
                .VideoProcessorSetStreamSourceRect(&self.vp, 0, true, Some(&src_rect));
            self.video_context
                .VideoProcessorSetStreamDestRect(&self.vp, 0, true, Some(&dst_rect));
            self.video_context
                .VideoProcessorSetOutputTargetRect(&self.vp, true, Some(&full_target));
        }
    }

    fn blit_and_present(
        &self,
        swap_chain: &IDXGISwapChain1,
        src_tex: &ID3D11Texture2D,
        subresource: u32,
    ) -> Result<()> {
        let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: subresource,
                },
            },
        };

        let mut in_view: Option<ID3D11VideoProcessorInputView> = None;
        unsafe {
            self.video_device
                .CreateVideoProcessorInputView(src_tex, &self.vp_enum, &in_desc, Some(&mut in_view))
                .map_err(|e| VeilError::D3D11("CreateVideoProcessorInputView", e))?;
        }

        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: BOOL(1),
            pInputSurface: ManuallyDrop::new(in_view),
            ..Default::default()
        };

        let blit_res = unsafe {
            self.video_context.VideoProcessorBlt(
                &self.vp,
                &self.out_view,
                0,
                std::slice::from_ref(&stream),
            )
        };

        // Release COM reference held inside ManuallyDrop
        unsafe {
            ManuallyDrop::drop(&mut stream.pInputSurface);
        }

        blit_res.map_err(|e| VeilError::D3D11("VideoProcessorBlt", e))?;

        unsafe {
            swap_chain
                .Present(0, DXGI_PRESENT(0))
                .ok()
                .map_err(|e| VeilError::D3D11("IDXGISwapChain1::Present", e))?;
        }

        Ok(())
    }
}

fn read_media_format(reader: &IMFSourceReader) -> Result<(u32, u32, RECT)> {
    let mt: IMFMediaType =
        unsafe { reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32) }
            .map_err(|e| VeilError::MediaFoundation("GetCurrentMediaType", e))?;

    let packed = unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) }
        .map_err(|e| VeilError::MediaFoundation("GetUINT64(MF_MT_FRAME_SIZE)", e))?;
    let tex_w = (packed >> 32) as u32;
    let tex_h = (packed & 0xFFFF_FFFF) as u32;

    let mut aperture = RECT {
        left: 0,
        top: 0,
        right: tex_w as i32,
        bottom: tex_h as i32,
    };

    let mut area = MFVideoArea::default();
    let area_bytes = unsafe {
        std::slice::from_raw_parts_mut(
            &mut area as *mut MFVideoArea as *mut u8,
            std::mem::size_of::<MFVideoArea>(),
        )
    };
    if unsafe { mt.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, area_bytes, None) }.is_ok()
        && area.Area.cx > 0
        && area.Area.cy > 0
    {
        aperture = RECT {
            left: area.OffsetX.value as i32,
            top: area.OffsetY.value as i32,
            right: area.OffsetX.value as i32 + area.Area.cx,
            bottom: area.OffsetY.value as i32 + area.Area.cy,
        };
    }

    Ok((tex_w, tex_h, aperture))
}

fn open_source(
    path: &Path,
    dxgi_manager: &IMFDXGIDeviceManager,
    seek_100ns: Option<i64>,
) -> Result<OpenedSource> {
    let mut attrs: Option<IMFAttributes> = None;
    unsafe {
        MFCreateAttributes(&mut attrs, 3)
            .map_err(|e| VeilError::MediaFoundation("MFCreateAttributes(Reader)", e))?;
    }
    let attrs = attrs.ok_or_else(|| {
        VeilError::MediaFoundation(
            "MFCreateAttributes(Reader) returned null",
            windows::core::Error::empty(),
        )
    })?;

    unsafe {
        attrs
            .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, dxgi_manager)
            .map_err(|e| VeilError::MediaFoundation("SetUnknown(D3D_MANAGER)", e))?;
        attrs
            .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
            .map_err(|e| VeilError::MediaFoundation("SetUINT32(HW_TRANSFORMS)", e))?;
        attrs
            .SetUINT32(&MF_LOW_LATENCY, 1)
            .map_err(|e| VeilError::MediaFoundation("SetUINT32(LOW_LATENCY)", e))?;
    }

    let url = HSTRING::from(path.as_os_str());
    let reader = unsafe { MFCreateSourceReaderFromURL(&url, &attrs) }
        .map_err(|e| VeilError::MediaFoundation("MFCreateSourceReaderFromURL", e))?;

    unsafe {
        reader
            .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
            .map_err(|e| VeilError::MediaFoundation("SetStreamSelection(ALL, false)", e))?;
        reader
            .SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true)
            .map_err(|e| VeilError::MediaFoundation("SetStreamSelection(VIDEO, true)", e))?;

        let mt = MFCreateMediaType()
            .map_err(|e| VeilError::MediaFoundation("MFCreateMediaType", e))?;
        mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(|e| VeilError::MediaFoundation("SetGUID(MAJOR_TYPE)", e))?;
        mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
            .map_err(|e| VeilError::MediaFoundation("SetGUID(SUBTYPE=NV12)", e))?;
        reader
            .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &mt)
            .map_err(|e| VeilError::MediaFoundation("SetCurrentMediaType(NV12)", e))?;
    }

    let (tex_w, tex_h, aperture) = read_media_format(&reader)?;

    let duration_sec = unsafe {
        reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
    }
    .ok()
    .and_then(|pv| u64::try_from(&pv).ok())
    .map(|d| d as f64 / 10_000_000.0)
    .unwrap_or(0.0);

    if let Some(pos) = seek_100ns {
        if pos > 0 {
            let pv = PROPVARIANT::from(pos);
            unsafe {
                let _ = reader.SetCurrentPosition(&GUID::zeroed(), &pv);
            }
        }
    }

    Ok(OpenedSource {
        reader,
        tex_w,
        tex_h,
        aperture,
        duration_sec,
    })
}

fn trim_gpu_and_ram(d3d_device: &ID3D11Device, d3d_context: &ID3D11DeviceContext) {
    unsafe {
        // Avoid ClearState() because PerMonitor worker threads share ID3D11DeviceContext
        // under ID3D11Multithread.
        d3d_context.Flush();
        if let Ok(dxgi3) = d3d_device.cast::<IDXGIDevice3>() {
            dxgi3.Trim();
        }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn build_pipelines(
    d3d_device: &ID3D11Device,
    d3d_context: &ID3D11DeviceContext,
    swap_chains: &[IDXGISwapChain1],
    opened: &OpenedSource,
    target_sizes: &[(i32, i32)],
    fit_modes: &[FitMode],
) -> Result<Vec<VideoPipeline>> {
    let mut pipelines = Vec::with_capacity(swap_chains.len().min(target_sizes.len()));
    for (i, (sc, &(w, h))) in swap_chains.iter().zip(target_sizes.iter()).enumerate() {
        let fit = fit_modes.get(i).copied().unwrap_or(FitMode::Cover);
        let out_size = (w.max(1) as u32, h.max(1) as u32);
        pipelines.push(VideoPipeline::new(
            d3d_device,
            d3d_context,
            sc,
            (opened.tex_w, opened.tex_h),
            out_size,
            opened.aperture,
            fit,
        )?);
    }
    Ok(pipelines)
}

fn player_thread_main(
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    dxgi_manager: IMFDXGIDeviceManager,
    swap_chains: Vec<IDXGISwapChain1>,
    host_raw: isize,
    start_instant: Instant,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, 0);
    }

    let mut source: Option<OpenedSource> = None;
    let mut pipelines: Vec<VideoPipeline> = Vec::new();
    let mut last_sizes: Vec<(u32, u32)> = Vec::new();

    let mut active_reload_seq: u64 = 0;
    let mut active_resize_seq: u64 = 0;
    let mut active_layout_seq: u64 = 0;

    let mut need_initial_frame = false;
    let mut last_pts_100ns: i64 = 0;
    let mut first_pts_100ns: Option<i64> = None;
    let mut epoch_instant: Option<Instant> = None;
    let mut paused_since: Option<Instant> = None;

    let (lock, cvar) = &*shared;

    loop {
        // 1. Read control snapshot & handle control changes / hibernation
        let (
            video_path,
            paused,
            fit_modes,
            target_sizes,
            output_occluded,
            reload_seq,
            resize_seq,
            layout_seq,
            shutdown,
        ) = {
            let mut st = lock.lock().expect("shared state mutex poisoned");

            // If idle/no video or hibernated while still paused, block until woken
            while !st.control.shutdown
                && st.control.reload_seq == active_reload_seq
                && (st.control.video_path.is_none()
                    || (st.control.paused && !need_initial_frame && source.is_none()))
            {
                st = cvar.wait(st).expect("shared state mutex poisoned");
            }

            (
                st.control.video_path.clone(),
                st.control.paused,
                st.control.fit_modes.clone(),
                st.control.target_sizes.clone(),
                st.control.output_occluded.clone(),
                st.control.reload_seq,
                st.control.resize_seq,
                st.control.layout_seq,
                st.control.shutdown,
            )
        };

        if shutdown {
            break;
        }

        // Handle new video source request
        if reload_seq != active_reload_seq {
            active_reload_seq = reload_seq;
            active_resize_seq = resize_seq;
            active_layout_seq = layout_seq;
            source = None;
            pipelines.clear();
            last_pts_100ns = 0;
            first_pts_100ns = None;
            epoch_instant = None;
            paused_since = None;

            if let Some(ref path) = video_path {
                match open_source(path, &dxgi_manager, None) {
                    Ok(opened) => {
                        match build_pipelines(
                            &d3d_device,
                            &d3d_context,
                            &swap_chains,
                            &opened,
                            &target_sizes,
                            &fit_modes,
                        ) {
                            Ok(vps) => {
                                let ap_w = (opened.aperture.right - opened.aperture.left) as u32;
                                let ap_h = (opened.aperture.bottom - opened.aperture.top) as u32;
                                {
                                    let mut st = lock.lock().expect("mutex poisoned");
                                    st.telemetry.video_width = ap_w;
                                    st.telemetry.video_height = ap_h;
                                    st.telemetry.duration = opened.duration_sec;
                                    st.telemetry.current_time = 0.0;
                                    st.telemetry.frame_count = 0;
                                    st.telemetry.ready = true;
                                    st.telemetry.hibernated = false;
                                    st.telemetry.last_error = None;
                                }
                                log_info!(
                                    "Opened NV12 SourceReader {}x{} (tex={}x{}, duration={:.2}s, outputs={})",
                                    ap_w,
                                    ap_h,
                                    opened.tex_w,
                                    opened.tex_h,
                                    opened.duration_sec,
                                    vps.len()
                                );
                                last_sizes = target_sizes
                                    .iter()
                                    .map(|&(w, h)| (w.max(1) as u32, h.max(1) as u32))
                                    .collect();
                                source = Some(opened);
                                pipelines = vps;
                                need_initial_frame = true;
                                post_media_notify(host_raw);
                            }
                            Err(e) => {
                                log_error!("VideoPipeline init failed: {}", e);
                                let mut st = lock.lock().expect("mutex poisoned");
                                st.telemetry.last_error = Some(e.to_string());
                                post_media_notify(host_raw);
                            }
                        }
                    }
                    Err(e) => {
                        log_error!("open_source failed: {}", e);
                        let mut st = lock.lock().expect("mutex poisoned");
                        st.telemetry.last_error = Some(e.to_string());
                        post_media_notify(host_raw);
                    }
                }
            }
            continue;
        }

        // Handle resize
        if resize_seq != active_resize_seq {
            active_resize_seq = resize_seq;
            pipelines.clear();
            unsafe {
                d3d_context.Flush();
            }
            for (i, sc) in swap_chains.iter().enumerate() {
                let (w, h) = target_sizes.get(i).copied().unwrap_or((1, 1));
                let new_size = (w.max(1) as u32, h.max(1) as u32);
                if last_sizes.get(i).copied() == Some(new_size) {
                    continue;
                }
                if let Err(e) = unsafe {
                    sc.ResizeBuffers(
                        2,
                        new_size.0,
                        new_size.1,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
                    )
                } {
                    log_warn!("SwapChain[{}] ResizeBuffers failed: {}", i, e);
                }
            }
            last_sizes = target_sizes
                .iter()
                .map(|&(w, h)| (w.max(1) as u32, h.max(1) as u32))
                .collect();
            if let Some(ref src) = source {
                match build_pipelines(
                    &d3d_device,
                    &d3d_context,
                    &swap_chains,
                    src,
                    &target_sizes,
                    &fit_modes,
                ) {
                    Ok(vps) => pipelines = vps,
                    Err(e) => log_warn!("Recreate VideoPipelines on resize failed: {}", e),
                }
            }
            active_layout_seq = layout_seq;
            need_initial_frame = true;
        } else if layout_seq != active_layout_seq {
            active_layout_seq = layout_seq;
            if let Some(ref src) = source {
                for (i, vp) in pipelines.iter().enumerate() {
                    let fit = fit_modes.get(i).copied().unwrap_or(FitMode::Cover);
                    vp.configure_layout(src.aperture, fit);
                }
            }
        }

        // Handle unpause from hibernation
        if !paused && source.is_none() {
            if let Some(ref path) = video_path {
                match open_source(path, &dxgi_manager, Some(last_pts_100ns)) {
                    Ok(opened) => {
                        match build_pipelines(
                            &d3d_device,
                            &d3d_context,
                            &swap_chains,
                            &opened,
                            &target_sizes,
                            &fit_modes,
                        ) {
                            Ok(vps) => {
                                last_sizes = target_sizes
                                    .iter()
                                    .map(|&(w, h)| (w.max(1) as u32, h.max(1) as u32))
                                    .collect();
                                source = Some(opened);
                                pipelines = vps;
                                first_pts_100ns = None;
                                epoch_instant = None;
                                paused_since = None;
                                need_initial_frame = true;
                                {
                                    let mut st = lock.lock().expect("mutex poisoned");
                                    st.telemetry.hibernated = false;
                                }
                                log_info!(
                                    "Resumed from hibernation at {:.2}s",
                                    last_pts_100ns as f64 / 10_000_000.0
                                );
                                post_media_notify(host_raw);
                            }
                            Err(e) => log_warn!("Resume VideoPipelines failed: {}", e),
                        }
                    }
                    Err(e) => log_warn!("Resume open_source failed: {}", e),
                }
            }
            continue;
        }

        // Handle paused grace window & hibernation
        if paused && !need_initial_frame {
            first_pts_100ns = None;
            epoch_instant = None;
            let now = Instant::now();
            let p_start = *paused_since.get_or_insert(now);
            let elapsed = now.saturating_duration_since(p_start);
            if elapsed >= HIBERNATE_GRACE {
                if source.is_some() {
                    source = None;
                    pipelines.clear();
                    trim_gpu_and_ram(&d3d_device, &d3d_context);
                    {
                        let mut st = lock.lock().expect("mutex poisoned");
                        st.telemetry.hibernated = true;
                    }
                    log_info!(
                        "Hibernated decoder & trimmed VRAM/RAM after {}s pause",
                        HIBERNATE_GRACE.as_secs()
                    );
                    post_media_notify(host_raw);
                }
                continue;
            }
            let remaining = HIBERNATE_GRACE.saturating_sub(elapsed);
            let st = lock.lock().expect("mutex poisoned");
            let _ = cvar.wait_timeout(st, remaining);
            continue;
        } else {
            paused_since = None;
        }

        if source.is_none() || pipelines.is_empty() {
            continue;
        }

        // Read next decoded hardware NV12 frame
        let mut flags: u32 = 0;
        let mut pts_100ns: i64 = 0;
        let mut sample: Option<IMFSample> = None;

        let read_res = unsafe {
            source.as_ref().unwrap().reader.ReadSample(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                0,
                None,
                Some(&mut flags),
                Some(&mut pts_100ns),
                Some(&mut sample),
            )
        };

        if let Err(e) = read_res {
            log_error!("IMFSourceReader::ReadSample failed: {}", e);
            let mut st = lock.lock().expect("mutex poisoned");
            st.telemetry.last_error = Some(e.to_string());
            source = None;
            pipelines.clear();
            post_media_notify(host_raw);
            continue;
        }

        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
            if let Some(ref mut src) = source {
                if let Ok((tw, th, ap)) = read_media_format(&src.reader) {
                    if tw != src.tex_w || th != src.tex_h {
                        src.tex_w = tw;
                        src.tex_h = th;
                        src.aperture = ap;
                        if let Ok(new_vps) = build_pipelines(
                            &d3d_device,
                            &d3d_context,
                            &swap_chains,
                            src,
                            &target_sizes,
                            &fit_modes,
                        ) {
                            pipelines = new_vps;
                        }
                    }
                }
            }
        }

        if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
            if let Some(ref src) = source {
                let pv = PROPVARIANT::from(0i64);
                unsafe {
                    let _ = src.reader.SetCurrentPosition(&GUID::zeroed(), &pv);
                }
            }
            first_pts_100ns = None;
            epoch_instant = None;
            last_pts_100ns = 0;
            continue;
        }

        let Some(sample) = sample else {
            continue;
        };

        // PTS pacing (skip wait for the initial frame)
        if !need_initial_frame {
            match (first_pts_100ns, epoch_instant) {
                (Some(f_pts), Some(epoch)) if pts_100ns > f_pts => {
                    let target_offset = Duration::from_nanos(((pts_100ns - f_pts) as u64) * 100);
                    let deadline = epoch + target_offset;
                    loop {
                        let now = Instant::now();
                        if now >= deadline {
                            break;
                        }
                        let st = lock.lock().expect("mutex poisoned");
                        if st.control.shutdown
                            || st.control.paused
                            || st.control.reload_seq != active_reload_seq
                            || st.control.resize_seq != active_resize_seq
                        {
                            break;
                        }
                        let _ = cvar.wait_timeout(st, deadline - now);
                    }
                }
                _ => {
                    first_pts_100ns = Some(pts_100ns);
                    epoch_instant = Some(Instant::now());
                }
            }

            let st = lock.lock().expect("mutex poisoned");
            if st.control.shutdown
                || st.control.paused
                || st.control.reload_seq != active_reload_seq
                || st.control.resize_seq != active_resize_seq
            {
                continue;
            }
        }

        // Extract DXGI texture & blit directly on GPU -> Present per visible output
        let present_res: Result<()> = (|| {
            let buf = unsafe { sample.GetBufferByIndex(0) }
                .map_err(|e| VeilError::MediaFoundation("IMFSample::GetBufferByIndex", e))?;
            let dxgi_buf: IMFDXGIBuffer = buf.cast().map_err(|_| {
                VeilError::Config(
                    "Decoder produced a CPU buffer instead of a D3D11 hardware texture. Use an H.264/HEVC MP4 or install the matching Microsoft Store Video Extension."
                        .into(),
                )
            })?;
            let mut raw_tex: *mut core::ffi::c_void = std::ptr::null_mut();
            unsafe { dxgi_buf.GetResource(&ID3D11Texture2D::IID, &mut raw_tex) }
                .map_err(|e| VeilError::MediaFoundation("IMFDXGIBuffer::GetResource", e))?;
            let src_tex: ID3D11Texture2D = unsafe { ID3D11Texture2D::from_raw(raw_tex) };
            let subresource = unsafe { dxgi_buf.GetSubresourceIndex() }
                .map_err(|e| VeilError::MediaFoundation("IMFDXGIBuffer::GetSubresourceIndex", e))?;

            let occluded_now = lock
                .lock()
                .expect("shared state mutex poisoned")
                .control
                .output_occluded
                .clone();

            for (i, (sc, vp)) in swap_chains.iter().zip(pipelines.iter()).enumerate() {
                let is_occ = occluded_now
                    .get(i)
                    .copied()
                    .unwrap_or_else(|| output_occluded.get(i).copied().unwrap_or(false));
                if need_initial_frame || !is_occ {
                    vp.blit_and_present(sc, &src_tex, subresource)?;
                }
            }
            Ok(())
        })();

        match present_res {
            Ok(()) => {
                last_pts_100ns = pts_100ns;
                let was_initial = need_initial_frame;
                need_initial_frame = false;

                let mut st = lock.lock().expect("mutex poisoned");
                st.telemetry.frame_count = st.telemetry.frame_count.saturating_add(1);
                st.telemetry.current_time = pts_100ns.max(0) as f64 / 10_000_000.0;
                if st.telemetry.startup_ms.is_none() {
                    let ms = start_instant.elapsed().as_millis();
                    st.telemetry.startup_ms = Some(ms);
                    log_info!("First GPU frame presented in {} ms", ms);
                    drop(st);
                    post_media_notify(host_raw);
                } else if was_initial {
                    drop(st);
                    post_media_notify(host_raw);
                }
            }
            Err(e) => {
                log_error!("GPU VideoProcessor blit/present failed: {}", e);
                let mut st = lock.lock().expect("mutex poisoned");
                st.telemetry.last_error = Some(e.to_string());
                source = None;
                pipelines.clear();
                post_media_notify(host_raw);
            }
        }
    }

    drop(source);
    pipelines.clear();
    trim_gpu_and_ram(&d3d_device, &d3d_context);
    unsafe {
        let _ = MFShutdown();
        CoUninitialize();
    }
}
