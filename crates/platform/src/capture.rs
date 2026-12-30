//! Hardware DXGI Desktop Duplication capture for live Liquid Glass refraction.
//!
//! Creates the D3D11 device on the exact `IDXGIAdapter1` that owns the target monitor
//! so hybrid GPU laptops (e.g. AMD iGPU + NVIDIA dGPU) duplicate cleanly.
use windows::core::*;
use windows::Win32::Foundation::{HMODULE, RECT, S_FALSE, S_OK};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

/// A monitor-local `(x, y, w, h)` rectangle, and whether it has to be drawn in any case.
pub type Region = ((i32, i32, i32, i32), bool);

/// Result of polling DXGI for a new desktop frame.
pub enum Poll {
    /// No new frame, or dirty rects did not touch any requested glass region.
    Unchanged,
    /// Duplication session was lost (display change, UAC, lock, sleep); recreate later.
    Lost,
    /// Which of the `regions` passed to `poll` have to be drawn again from `picture`.
    Updated(Vec<bool>),
}

struct FrameGuard(IDXGIOutputDuplication);
impl Drop for FrameGuard {
    fn drop(&mut self) {
        let _ = unsafe { self.0.ReleaseFrame() };
    }
}

pub struct DesktopCapture {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dupl: IDXGIOutputDuplication,
    pub w: i32,
    pub h: i32,
    cached: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    /// Places the graphics card still compares.
    asked: Vec<(RECT, ID3D11Query)>,
}

/// Clamps a monitor-local `(x, y, w, h)` rectangle to `0..mw, 0..mh`, returning `(left, top, right, bottom)`.
fn clamp_region(x: i32, y: i32, w: i32, h: i32, mw: i32, mh: i32) -> (i32, i32, i32, i32) {
    let rx = x.clamp(0, mw);
    let ry = y.clamp(0, mh);
    let rx2 = (x + w).clamp(0, mw);
    let ry2 = (y + h).clamp(0, mh);
    (rx, ry, rx2, ry2)
}

fn rect_intersects_any(rx: i32, ry: i32, rx2: i32, ry2: i32, rects: &[RECT]) -> bool {
    rects.iter().any(|d| d.left < rx2 && d.right > rx && d.top < ry2 && d.bottom > ry)
}

/// Whether a new frame may show something else there.
fn touched(rx: i32, ry: i32, rx2: i32, ry2: i32, dirty: &[RECT]) -> bool {
    rx2 > rx && ry2 > ry && (dirty.is_empty() || rect_intersects_any(rx, ry, rx2, ry2, dirty))
}

impl DesktopCapture {
    /// Opens a duplication session for the monitor whose desktop rect starts at `(mx, my)` with size `(mw, mh)`.
    pub fn new(mx: i32, my: i32, mw: i32, mh: i32) -> Result<Self> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            let mut exact: Option<(IDXGIAdapter1, IDXGIOutput)> = None;
            let mut by_origin: Option<(IDXGIAdapter1, IDXGIOutput)> = None;
            let mut ai = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(ai) {
                ai += 1;
                let mut oi = 0u32;
                while let Ok(output) = adapter.EnumOutputs(oi) {
                    oi += 1;
                    let Ok(desc) = output.GetDesc() else { continue };
                    let r = desc.DesktopCoordinates;
                    if r.left == mx && r.top == my && r.right == mx + mw && r.bottom == my + mh {
                        exact = Some((adapter.clone(), output));
                        break;
                    }
                    if by_origin.is_none() && r.left == mx && r.top == my {
                        by_origin = Some((adapter.clone(), output));
                    }
                }
                if exact.is_some() {
                    break;
                }
            }
            let (adapter, output) = exact.or(by_origin).ok_or_else(|| Error::from(DXGI_ERROR_NOT_FOUND))?;
            let mut device = None;
            let mut ctx = None;
            D3D11CreateDevice(
                Some(&adapter.cast::<IDXGIAdapter>()?),
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
            let device = device.ok_or_else(|| Error::from(DXGI_ERROR_DEVICE_REMOVED))?;
            let ctx = ctx.ok_or_else(|| Error::from(DXGI_ERROR_DEVICE_REMOVED))?;
            let dupl = output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
            let desc = output.GetDesc()?;
            let r = desc.DesktopCoordinates;
            Ok(Self { device, ctx, dupl, w: (r.right - r.left).max(1), h: (r.bottom - r.top).max(1), cached: None, asked: vec![] })
        }
    }

    /// The device all of this is on.
    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }
    /// The desktop as `poll` has last seen it.
    pub fn picture(&self) -> Option<&ID3D11ShaderResourceView> {
        self.cached.as_ref().map(|c| &c.1)
    }
    /// The next `poll` may bring something even if the desktop stays as it is.
    pub fn undecided(&self) -> bool {
        !self.asked.is_empty()
    }

    fn ensure_cached(&mut self, w: u32, h: u32) -> Result<(ID3D11Texture2D, bool)> {
        if let Some((ref tex, _)) = self.cached {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { tex.GetDesc(&mut desc) };
            if desc.Width == w && desc.Height == h {
                return Ok((tex.clone(), false));
            }
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut tex))? };
        let tex = tex.ok_or_else(|| Error::from(DXGI_ERROR_DEVICE_REMOVED))?;
        self.cached = Some((tex.clone(), self.view(&tex)?));
        Ok((tex, true))
    }
    fn view(&self, tex: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let mut view = None;
        unsafe { self.device.CreateShaderResourceView(tex, None, Some(&mut view))? };
        view.ok_or_else(|| Error::from(DXGI_ERROR_DEVICE_REMOVED))
    }

    /// Where the graphics card has found something new by now.
    fn answers(&mut self) -> Vec<RECT> {
        let mut new = vec![];
        let ctx = &self.ctx;
        self.asked.retain(|(r, q)| {
            let mut n = 0u64;
            // `ID3D11DeviceContext::GetData` does not tell an answer from none.
            let hr = unsafe { (Interface::vtable(ctx).GetData)(Interface::as_raw(ctx), Interface::as_raw(q), &mut n as *mut u64 as _, size_of::<u64>() as u32, 0) };
            if hr.is_err() || hr == S_OK && n > 0 {
                new.push(*r);
            }
            hr == S_FALSE
        });
        new
    }

    /// Acquires a desktop frame if available, and says which of the `regions`
    /// have to be drawn again: those that ask for it, and those that show something else now. Windows also reports what
    /// only we have drawn, and all of a window when a bit of it changes, so `compare` lets the graphics card look first.
    pub fn poll(&mut self, regions: &[Region], compare: impl Fn(&ID3D11ShaderResourceView, &ID3D11ShaderResourceView, RECT) -> Result<ID3D11Query>) -> Poll {
        if regions.is_empty() {
            return Poll::Unchanged;
        }
        let timeout = if self.cached.is_none() { 16 } else { 0 };
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res = None;
        let mut dirty: Vec<RECT> = vec![];
        let mut new = self.answers();
        let places: Vec<RECT> = regions.iter().map(|&((x, y, w, h), _)| clamp_region(x, y, w, h, self.w, self.h)).map(|(left, top, right, bottom)| RECT { left, top, right, bottom }).collect();
        match unsafe { self.dupl.AcquireNextFrame(timeout, &mut info, &mut res) } {
            Ok(()) => {
                let _guard = FrameGuard(self.dupl.clone());
                if info.LastPresentTime != 0 {
                    if let Some(res) = res {
                        let Ok(src_tex) = res.cast::<ID3D11Texture2D>() else { return Poll::Lost };
                        let mut desc = D3D11_TEXTURE2D_DESC::default();
                        unsafe { src_tex.GetDesc(&mut desc) };
                        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                            return Poll::Lost;
                        }
                        self.w = desc.Width as i32;
                        self.h = desc.Height as i32;
                        let Ok((cached, newly_created)) = self.ensure_cached(desc.Width, desc.Height) else {
                            return Poll::Lost;
                        };
                        if !newly_created && info.TotalMetadataBufferSize > 0 {
                            let max_rects = (info.TotalMetadataBufferSize as usize / size_of::<RECT>()).max(1);
                            dirty.resize(max_rects, RECT::default());
                            let mut required = 0u32;
                            let bytes = (dirty.len() * size_of::<RECT>()) as u32;
                            if unsafe { self.dupl.GetFrameDirtyRects(bytes, dirty.as_mut_ptr(), &mut required) }.is_ok() {
                                let count = (required as usize / size_of::<RECT>()).min(dirty.len());
                                dirty.truncate(count);
                            } else {
                                dirty.clear();
                            }
                            let max_moves = (info.TotalMetadataBufferSize as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()).max(1);
                            let mut moves = vec![DXGI_OUTDUPL_MOVE_RECT::default(); max_moves];
                            let mut move_required = 0u32;
                            let move_bytes = (moves.len() * size_of::<DXGI_OUTDUPL_MOVE_RECT>()) as u32;
                            if unsafe { self.dupl.GetFrameMoveRects(move_bytes, moves.as_mut_ptr(), &mut move_required) }.is_ok() {
                                let count = (move_required as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()).min(moves.len());
                                for m in &moves[..count] {
                                    dirty.push(m.DestinationRect);
                                }
                            }
                        }
                        if newly_created {
                            new.extend(&places);
                        } else {
                            let changed = places.iter().zip(regions).filter(|(p, r)| !r.1 && touched(p.left, p.top, p.right, p.bottom, &dirty));
                            let (Ok(now), Some(before)) = (self.view(&src_tex), self.picture().cloned()) else { return Poll::Lost };
                            for (p, _) in changed {
                                match compare(&before, &now, *p) {
                                    Ok(q) => self.asked.push((*p, q)),
                                    Err(_) => new.push(*p),
                                }
                            }
                        }
                        unsafe {
                            self.ctx.CopyResource(&cached, &src_tex);
                            self.ctx.Flush();
                        }
                    }
                }
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
            Err(_) => return Poll::Lost,
        }

        if self.cached.is_none() {
            return Poll::Unchanged;
        }
        let wanted: Vec<bool> = places.iter().zip(regions).map(|(p, r)| p.right > p.left && p.bottom > p.top && (r.1 || rect_intersects_any(p.left, p.top, p.right, p.bottom, &new))).collect();
        if wanted.contains(&true) {
            Poll::Updated(wanted)
        } else {
            Poll::Unchanged
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_region_stays_within_monitor_bounds() {
        assert_eq!(clamp_region(-10, 20, 100, 50, 1920, 1080), (0, 20, 90, 70));
        assert_eq!(clamp_region(1900, 1060, 100, 50, 1920, 1080), (1900, 1060, 1920, 1080));
        assert_eq!(clamp_region(2000, 1200, 50, 50, 1920, 1080), (1920, 1080, 1920, 1080));
        assert_eq!(clamp_region(-50, -50, 20, 20, 1920, 1080), (0, 0, 0, 0));
    }

    #[test]
    fn dirty_and_move_rect_intersection_gating() {
        let dirty = [RECT { left: 100, top: 200, right: 300, bottom: 400 }];
        assert!(rect_intersects_any(250, 350, 400, 500, &dirty));
        assert!(!rect_intersects_any(300, 200, 400, 400, &dirty), "touching edge does not overlap");
        assert!(!rect_intersects_any(0, 0, 100, 100, &dirty));
    }

    #[test]
    fn a_new_frame_touches_what_its_rects_reach() {
        let dirty = [RECT { left: 500, top: 500, right: 600, bottom: 600 }];
        assert!(!touched(10, 10, 110, 110, &dirty));
        assert!(touched(520, 520, 700, 700, &dirty));
        assert!(touched(10, 10, 110, 110, &[]), "all of it may be new if nothing is said about it");
        assert!(!touched(10, 10, 10, 110, &[]), "nothing can be seen there");
    }
}
