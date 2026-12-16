pub mod workerw;

use crate::config::FitMode;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::Media::MediaFoundation::MFVideoNormalizedRect;
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

#[derive(Debug, Clone, Copy)]
pub struct MonitorInfo {
    pub index: usize,
    pub is_primary: bool,
    pub rect: RECT,
    pub work_area: RECT,
}

impl MonitorInfo {
    pub fn width(&self) -> i32 {
        (self.rect.right - self.rect.left).max(1)
    }

    pub fn height(&self) -> i32 {
        (self.rect.bottom - self.rect.top).max(1)
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _lprect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let is_primary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
            list.push(MonitorInfo {
                index: 0,
                is_primary,
                rect: mi.rcMonitor,
                work_area: mi.rcWork,
            });
        }
        BOOL(1)
    }

    let mut monitors: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }

    // Sort primary monitor first, then left-to-right, top-to-bottom.
    monitors.sort_by_key(|m| (!m.is_primary, m.rect.left, m.rect.top));
    for (idx, mon) in monitors.iter_mut().enumerate() {
        mon.index = idx;
    }
    monitors
}

pub fn virtual_screen_monitor(monitors: &[MonitorInfo]) -> Option<MonitorInfo> {
    let first = monitors.first()?;
    let mut rect = first.rect;
    let mut work_area = first.work_area;
    for mon in &monitors[1..] {
        rect.left = rect.left.min(mon.rect.left);
        rect.top = rect.top.min(mon.rect.top);
        rect.right = rect.right.max(mon.rect.right);
        rect.bottom = rect.bottom.max(mon.rect.bottom);

        work_area.left = work_area.left.min(mon.work_area.left);
        work_area.top = work_area.top.min(mon.work_area.top);
        work_area.right = work_area.right.max(mon.work_area.right);
        work_area.bottom = work_area.bottom.max(mon.work_area.bottom);
    }
    Some(MonitorInfo {
        index: 0,
        is_primary: true,
        rect,
        work_area,
    })
}

#[allow(dead_code)]
pub fn compute_video_layout(
    video_w: u32,
    video_h: u32,
    target_w: i32,
    target_h: i32,
    fit: FitMode,
) -> (MFVideoNormalizedRect, RECT) {
    let tw = target_w.max(1);
    let th = target_h.max(1);

    let full_src = MFVideoNormalizedRect {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    };
    let full_dst = RECT {
        left: 0,
        top: 0,
        right: tw,
        bottom: th,
    };

    if video_w == 0 || video_h == 0 {
        return (full_src, full_dst);
    }

    let video_ar = video_w as f64 / video_h as f64;
    let target_ar = tw as f64 / th as f64;

    match fit {
        FitMode::Fill => (full_src, full_dst),
        FitMode::Cover => {
            if (video_ar - target_ar).abs() < 1e-4 {
                return (full_src, full_dst);
            }
            if video_ar > target_ar {
                // Video is wider than target -> crop left & right evenly
                let norm_w = (target_ar / video_ar) as f32;
                let margin = (1.0 - norm_w) * 0.5;
                (
                    MFVideoNormalizedRect {
                        left: margin,
                        top: 0.0,
                        right: 1.0 - margin,
                        bottom: 1.0,
                    },
                    full_dst,
                )
            } else {
                // Video is taller than target -> crop top & bottom evenly
                let norm_h = (video_ar / target_ar) as f32;
                let margin = (1.0 - norm_h) * 0.5;
                (
                    MFVideoNormalizedRect {
                        left: 0.0,
                        top: margin,
                        right: 1.0,
                        bottom: 1.0 - margin,
                    },
                    full_dst,
                )
            }
        }
        FitMode::Contain => {
            if (video_ar - target_ar).abs() < 1e-4 {
                return (full_src, full_dst);
            }
            if video_ar > target_ar {
                // Letterbox top & bottom
                let scaled_h = ((tw as f64) / video_ar).round() as i32;
                let top = (th - scaled_h) / 2;
                (
                    full_src,
                    RECT {
                        left: 0,
                        top,
                        right: tw,
                        bottom: top + scaled_h,
                    },
                )
            } else {
                // Pillarbox left & right
                let scaled_w = ((th as f64) * video_ar).round() as i32;
                let left = (tw - scaled_w) / 2;
                (
                    full_src,
                    RECT {
                        left,
                        top: 0,
                        right: left + scaled_w,
                        bottom: th,
                    },
                )
            }
        }
    }
}

pub fn compute_pixel_rects(
    aperture: RECT,
    target_w: i32,
    target_h: i32,
    fit: FitMode,
) -> (RECT, RECT) {
    let ap_w = (aperture.right - aperture.left).max(1);
    let ap_h = (aperture.bottom - aperture.top).max(1);
    let tw = target_w.max(1);
    let th = target_h.max(1);

    let full_dst = RECT {
        left: 0,
        top: 0,
        right: tw,
        bottom: th,
    };

    let video_ar = ap_w as f64 / ap_h as f64;
    let target_ar = tw as f64 / th as f64;

    match fit {
        FitMode::Fill => (aperture, full_dst),
        FitMode::Cover => {
            if (video_ar - target_ar).abs() < 1e-4 {
                return (aperture, full_dst);
            }
            if video_ar > target_ar {
                let crop_w = ((ap_h as f64) * target_ar).round() as i32;
                let crop_w = crop_w.clamp(1, ap_w);
                let dx = (ap_w - crop_w) / 2;
                (
                    RECT {
                        left: aperture.left + dx,
                        top: aperture.top,
                        right: aperture.left + dx + crop_w,
                        bottom: aperture.bottom,
                    },
                    full_dst,
                )
            } else {
                let crop_h = ((ap_w as f64) / target_ar).round() as i32;
                let crop_h = crop_h.clamp(1, ap_h);
                let dy = (ap_h - crop_h) / 2;
                (
                    RECT {
                        left: aperture.left,
                        top: aperture.top + dy,
                        right: aperture.right,
                        bottom: aperture.top + dy + crop_h,
                    },
                    full_dst,
                )
            }
        }
        FitMode::Contain => {
            if (video_ar - target_ar).abs() < 1e-4 {
                return (aperture, full_dst);
            }
            if video_ar > target_ar {
                let scaled_h = (((tw as f64) / video_ar).round() as i32).clamp(1, th);
                let top = (th - scaled_h) / 2;
                (
                    aperture,
                    RECT {
                        left: 0,
                        top,
                        right: tw,
                        bottom: top + scaled_h,
                    },
                )
            } else {
                let scaled_w = (((th as f64) * video_ar).round() as i32).clamp(1, tw);
                let left = (tw - scaled_w) / 2;
                (
                    aperture,
                    RECT {
                        left,
                        top: 0,
                        right: left + scaled_w,
                        bottom: th,
                    },
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn cover_4k_on_1440p_exact_16_9() {
        let (src, dst) = compute_video_layout(3840, 2160, 2560, 1440, FitMode::Cover);
        assert!(approx(src.left, 0.0));
        assert!(approx(src.top, 0.0));
        assert!(approx(src.right, 1.0));
        assert!(approx(src.bottom, 1.0));
        assert_eq!((dst.left, dst.top, dst.right, dst.bottom), (0, 0, 2560, 1440));
    }

    #[test]
    fn cover_ultrawide_on_16_9_crops_sides() {
        // 3440x1440 (21:9) on 1920x1080 (16:9)
        let (src, dst) = compute_video_layout(3440, 1440, 1920, 1080, FitMode::Cover);
        let expected_w = (1920.0 / 1080.0) / (3440.0 / 1440.0);
        let expected_margin = ((1.0 - expected_w) * 0.5) as f32;
        assert!(approx(src.left, expected_margin));
        assert!(approx(src.right, 1.0 - expected_margin));
        assert!(approx(src.top, 0.0));
        assert!(approx(src.bottom, 1.0));
        assert_eq!((dst.right, dst.bottom), (1920, 1080));
    }

    #[test]
    fn cover_4_3_on_16_9_crops_vertical() {
        let (src, dst) = compute_video_layout(1600, 1200, 1920, 1080, FitMode::Cover);
        // 4/3 / (16/9) = 0.75 -> margin = 0.125
        assert!(approx(src.left, 0.0));
        assert!(approx(src.right, 1.0));
        assert!(approx(src.top, 0.125));
        assert!(approx(src.bottom, 0.875));
        assert_eq!((dst.right, dst.bottom), (1920, 1080));
    }

    #[test]
    fn contain_portrait_on_16_9_pillarboxes() {
        // 1080x1920 on 2560x1440 -> scaled_w = 1440 * (1080/1920) = 810
        let (src, dst) = compute_video_layout(1080, 1920, 2560, 1440, FitMode::Contain);
        assert!(approx(src.left, 0.0) && approx(src.right, 1.0));
        assert_eq!(dst.top, 0);
        assert_eq!(dst.bottom, 1440);
        assert_eq!(dst.right - dst.left, 810);
        assert_eq!(dst.left, (2560 - 810) / 2);
    }

    #[test]
    fn fill_stretches_full_bounds() {
        let (src, dst) = compute_video_layout(1080, 1920, 2560, 1440, FitMode::Fill);
        assert!(approx(src.left, 0.0) && approx(src.top, 0.0));
        assert!(approx(src.right, 1.0) && approx(src.bottom, 1.0));
        assert_eq!((dst.left, dst.top, dst.right, dst.bottom), (0, 0, 2560, 1440));
    }

    #[test]
    fn pixel_rects_cover_4k_on_1440p() {
        let ap = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        let (src, dst) = compute_pixel_rects(ap, 2560, 1440, FitMode::Cover);
        assert_eq!((src.left, src.top, src.right, src.bottom), (0, 0, 3840, 2160));
        assert_eq!((dst.left, dst.top, dst.right, dst.bottom), (0, 0, 2560, 1440));
    }

    #[test]
    fn pixel_rects_cover_ultrawide_with_aperture() {
        let ap = RECT {
            left: 0,
            top: 0,
            right: 3440,
            bottom: 1440,
        };
        let (src, dst) = compute_pixel_rects(ap, 1920, 1080, FitMode::Cover);
        assert_eq!(src.bottom - src.top, 1440);
        assert_eq!(src.right - src.left, 2560);
        assert_eq!(src.left, 440);
        assert_eq!((dst.left, dst.top, dst.right, dst.bottom), (0, 0, 1920, 1080));
    }

    #[test]
    fn pixel_rects_contain_portrait() {
        let ap = RECT {
            left: 0,
            top: 0,
            right: 1080,
            bottom: 1920,
        };
        let (src, dst) = compute_pixel_rects(ap, 2560, 1440, FitMode::Contain);
        assert_eq!((src.left, src.top, src.right, src.bottom), (0, 0, 1080, 1920));
        assert_eq!(dst.left, (2560 - 810) / 2);
        assert_eq!(dst.right - dst.left, 810);
        assert_eq!(dst.bottom - dst.top, 1440);
    }

    #[test]
    fn virtual_screen_monitor_empty_returns_none() {
        assert!(virtual_screen_monitor(&[]).is_none());
    }

    #[test]
    fn virtual_screen_monitor_single_matches_input() {
        let m = MonitorInfo {
            index: 0,
            is_primary: true,
            rect: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_area: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1032,
            },
        };
        let v = virtual_screen_monitor(&[m]).unwrap();
        assert_eq!(v.width(), 1920);
        assert_eq!(v.height(), 1080);
        assert_eq!(
            (v.rect.left, v.rect.top, v.rect.right, v.rect.bottom),
            (0, 0, 1920, 1080)
        );
    }

    #[test]
    fn virtual_screen_monitor_unions_negative_coords() {
        let left = MonitorInfo {
            index: 1,
            is_primary: false,
            rect: RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            },
            work_area: RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1040,
            },
        };
        let primary = MonitorInfo {
            index: 0,
            is_primary: true,
            rect: RECT {
                left: 0,
                top: 0,
                right: 2560,
                bottom: 1440,
            },
            work_area: RECT {
                left: 0,
                top: 0,
                right: 2560,
                bottom: 1400,
            },
        };
        let v = virtual_screen_monitor(&[primary, left]).unwrap();
        assert_eq!(
            (v.rect.left, v.rect.top, v.rect.right, v.rect.bottom),
            (-1920, 0, 2560, 1440)
        );
        assert_eq!(v.width(), 4480);
        assert_eq!(v.height(), 1440);
    }
}
