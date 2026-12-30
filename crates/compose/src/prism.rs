//! Liquid Glass on the graphics card: the optics of `liquid`, at every pixel of the glass and without the picture of the
//! desktop ever leaving the card.
use crate::liquid::{LiquidParams, Optics, SharpImage};
use crate::Gfx;
use std::cell::RefCell;
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{FreeLibrary, E_FAIL, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct3D::Fxc::pD3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;

const SHADERS: &str = include_str!("prism.hlsl");
const MAX_MASKS: usize = 24;

/// What the shaders are told, as in `prism.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Told {
    start: [f32; 2],
    way: [f32; 2],
    low: [f32; 2],
    high: [f32; 2],
    from: [f32; 2],
    spread: i32,
    mask_count: i32,
    at: [f32; 2],
    half: [f32; 2],
    patch: [f32; 2],
    held: [f32; 2],
    held_small: [f32; 2],
    radius: f32,
    bezel: f32,
    inner: f32,
    pad: f32,
    zoom: f32,
    lip_inv: f32,
    tint: [f32; 3],
    tint_a: f32,
    sat: f32,
    gain: f32,
    bias: f32,
    lip: f32,
    scale: f32,
    bezel_only: i32,
    margin: f32,
    unused_pad: f32,
    masks: [[f32; 4]; MAX_MASKS],
}

const _: () = assert!(size_of::<Told>() == 160 + MAX_MASKS * 16);

impl Default for Told {
    fn default() -> Self {
        Self {
            start: [0.0; 2],
            way: [0.0; 2],
            low: [0.0; 2],
            high: [0.0; 2],
            from: [0.0; 2],
            spread: 0,
            mask_count: 0,
            at: [0.0; 2],
            half: [0.0; 2],
            patch: [0.0; 2],
            held: [0.0; 2],
            held_small: [0.0; 2],
            radius: 0.0,
            bezel: 0.0,
            inner: 0.0,
            pad: 0.0,
            zoom: 0.0,
            lip_inv: 0.0,
            tint: [0.0; 3],
            tint_a: 0.0,
            sat: 0.0,
            gain: 0.0,
            bias: 0.0,
            lip: 0.0,
            scale: 0.0,
            bezel_only: 0,
            margin: 0.0,
            unused_pad: 0.0,
            masks: [[0.0; 4]; MAX_MASKS],
        }
    }
}

/// Safe half-pixel-aligned exclusion bounds `(left_safe, top_safe, right_safe, bottom_safe)` for a
/// glass rectangle so bilinear taps outside the mask never touch the surface or its outer hairline.
pub fn mask_rect(rect: nacho_smooth_shapes::Rect, margin: f32) -> [f32; 4] {
    [rect.x.floor() - margin - 0.5, rect.y.floor() - margin - 0.5, rect.right().ceil() + margin + 0.5, rect.bottom().ceil() + margin + 0.5]
}

fn pack_masks(src: &[[f32; 4]]) -> (i32, [[f32; 4]; MAX_MASKS]) {
    let mut out = [[0.0; 4]; MAX_MASKS];
    let n = src.len().min(MAX_MASKS);
    out[..n].copy_from_slice(&src[..n]);
    for extra in src.iter().skip(MAX_MASKS) {
        let last = &mut out[MAX_MASKS - 1];
        last[0] = last[0].min(extra[0]);
        last[1] = last[1].min(extra[1]);
        last[2] = last[2].max(extra[2]);
        last[3] = last[3].max(extra[3]);
    }
    (n as i32, out)
}

/// A picture that is drawn to and read from again.
struct Step {
    size: (u32, u32),
    to: ID3D11RenderTargetView,
    from: ID3D11ShaderResourceView,
}

pub struct Prism {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    surfaces: CompositionGraphicsDevice,
    compositor: Compositor,
    vs: ID3D11VertexShader,
    blur: ID3D11PixelShader,
    shrink: ID3D11PixelShader,
    bend: ID3D11PixelShader,
    differ: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    told: ID3D11Buffer,
    /// Two for what is behind the glass, and two a quarter as large for what it mirrors.
    steps: RefCell<[Option<Step>; 4]>,
}

/// What one piece of glass shows. It belongs to the `Prism` that has made it.
pub struct Pane {
    surface: CompositionDrawingSurface,
    pub brush: CompositionSurfaceBrush,
    size: (i32, i32),
    device: ID3D11Device,
}

fn made<T>(v: Option<T>) -> Result<T> {
    v.ok_or_else(|| E_FAIL.into())
}

/// The compiler of Windows is only in memory while it is needed.
fn compile(entries: &[(PCSTR, PCSTR)]) -> Result<Vec<Vec<u8>>> {
    const OPTIMIZE: u32 = 1 << 15;
    unsafe {
        let lib = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let run = || -> Result<Vec<Vec<u8>>> {
            let f = GetProcAddress(lib, s!("D3DCompile")).ok_or_else(Error::from_thread)?;
            let f = made(std::mem::transmute::<unsafe extern "system" fn() -> isize, pD3DCompile>(f))?;
            let one = |(entry, target): &(PCSTR, PCSTR)| -> Result<Vec<u8>> {
                let (mut code, mut said) = (None::<ID3DBlob>, None::<ID3DBlob>);
                let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
                let done = f(
                    SHADERS.as_ptr() as _,
                    SHADERS.len(),
                    PCSTR::null(),
                    std::ptr::null(),
                    std::mem::zeroed(),
                    *entry,
                    *target,
                    OPTIMIZE,
                    0,
                    std::mem::transmute::<*mut Option<ID3DBlob>, OutRef<ID3DBlob>>(&mut code),
                    std::mem::transmute::<*mut Option<ID3DBlob>, OutRef<ID3DBlob>>(&mut said),
                );
                if let Some(e) = said.filter(|_| done.is_err()) {
                    return Err(Error::new(done, String::from_utf8_lossy(&bytes(&e))));
                }
                done.ok()?;
                Ok(bytes(&made(code)?))
            };
            entries.iter().map(one).collect()
        };
        let all = run();
        let _ = FreeLibrary(lib);
        all
    }
}

impl Prism {
    /// `device`: the one that has the pictures of the desktop.
    pub fn new(gfx: &Gfx, device: &ID3D11Device) -> Result<Prism> {
        unsafe {
            let code = compile(&[(s!("whole"), s!("vs_4_0")), (s!("blur"), s!("ps_4_0")), (s!("shrink"), s!("ps_4_0")), (s!("bend"), s!("ps_4_0")), (s!("differ"), s!("ps_4_0"))])?;
            let pixel = |i: usize| -> Result<ID3D11PixelShader> {
                let mut s = None;
                device.CreatePixelShader(&code[i], None, Some(&mut s))?;
                made(s)
            };
            let (mut vs, mut sampler, mut told) = (None, None, None);
            device.CreateVertexShader(&code[0], None, Some(&mut vs))?;
            let edge = D3D11_TEXTURE_ADDRESS_CLAMP;
            let how = D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: edge, AddressV: edge, AddressW: edge, MaxLOD: f32::MAX, ..Default::default() };
            device.CreateSamplerState(&how, Some(&mut sampler))?;
            let room = D3D11_BUFFER_DESC { ByteWidth: size_of::<Told>() as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            device.CreateBuffer(&room, None, Some(&mut told))?;
            Ok(Prism {
                ctx: device.GetImmediateContext()?,
                surfaces: gfx.compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device.cast::<IDXGIDevice>()?)?,
                compositor: gfx.compositor.clone(),
                vs: made(vs)?,
                blur: pixel(1)?,
                shrink: pixel(2)?,
                bend: pixel(3)?,
                differ: pixel(4)?,
                sampler: made(sampler)?,
                told: made(told)?,
                steps: Default::default(),
                device: device.clone(),
            })
        }
    }

    fn tell(&self, told: &Told) {
        unsafe { self.ctx.UpdateSubresource(&self.told, 0, None, told as *const Told as _, 0, 0) }
    }
    fn pass(&self, shader: &ID3D11PixelShader, from: [Option<&ID3D11ShaderResourceView>; 2], to: Option<&ID3D11RenderTargetView>, (x, y, w, h): (f32, f32, f32, f32)) {
        unsafe {
            let c = &self.ctx;
            // Nothing can be read from while it is drawn to.
            c.PSSetShaderResources(0, Some(&[None, None]));
            c.OMSetRenderTargets(Some(&[to.cloned()]), None);
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetDepthStencilState(None, 0);
            c.RSSetState(None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: x, TopLeftY: y, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(shader, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.told.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.PSSetShaderResources(0, Some(&from.map(|v| v.cloned())));
            c.Draw(3, 0);
            c.PSSetShaderResources(0, Some(&[None, None]));
            c.OMSetRenderTargets(None, None);
        }
    }

    /// Room for pictures of that size at least.
    fn make_room(&self, (w, h): (u32, u32)) -> Result<()> {
        for (i, s) in self.steps.borrow_mut().iter_mut().enumerate() {
            let (w, h) = if i < 2 { (w, h) } else { (w.div_ceil(4), h.div_ceil(4)) };
            if s.as_ref().is_some_and(|s| s.size.0 >= w && s.size.1 >= h) {
                continue;
            }
            let size = s.as_ref().map_or((w, h), |s| (s.size.0.max(w), s.size.1.max(h)));
            let what = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R10G10B10A2_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            unsafe {
                let (mut t, mut to, mut from) = (None, None, None);
                self.device.CreateTexture2D(&what, None, Some(&mut t))?;
                let t: ID3D11Texture2D = made(t)?;
                self.device.CreateRenderTargetView(&t, None, Some(&mut to))?;
                self.device.CreateShaderResourceView(&t, None, Some(&mut from))?;
                *s = Some(Step { size, to: made(to)?, from: made(from)? });
            }
        }
        Ok(())
    }

    /// Draw the glass `p` describes. `target` hands over what to draw it on and where on that, once it is asked.
    /// When `bezel_only` is true (live self-visible desktop capture), `masks` are excluded from all desktop reads
    /// and only the curved bezel is drawn with premultiplied alpha over the live compositor backdrop.
    fn draw(
        &self,
        desktop: &ID3D11ShaderResourceView,
        screen: (f32, f32),
        p: &LiquidParams,
        bezel_only: bool,
        masks: &[[f32; 4]],
        margin: f32,
        target: impl FnOnce() -> Result<(ID3D11Texture2D, POINT)>,
    ) -> Result<()> {
        let (w, h) = size(p);
        let (wf, hf) = (w as f32, h as f32);
        let o = Optics::new(p, (wf, hf), 1.0);
        let pad = o.pad as f32;
        let (pw, ph) = (wf + pad * 2.0, hf + pad * 2.0);
        self.make_room((pw as u32, ph as u32))?;
        let steps = self.steps.borrow();
        let [Some(first), Some(second), Some(small), Some(smaller)] = &*steps else { return Err(E_FAIL.into()) };
        let held = |s: &Step| [s.size.0 as f32, s.size.1 as f32];
        let (all, few) = ((pw, ph), ((pw / 4.0).ceil(), (ph / 4.0).ceil()));
        let (mask_count, packed_masks) = pack_masks(masks);
        // `size`: how much of `from` is in use.
        let step = |shader: &ID3D11PixelShader, from: (&ID3D11ShaderResourceView, [f32; 2]), size: (f32, f32), to: (&Step, (f32, f32)), start: [f32; 2], way: [f32; 2], spread: usize, apply_masks: bool| {
            self.tell(&Told {
                start,
                way,
                low: [0.5; 2],
                high: [size.0 - 0.5, size.1 - 0.5],
                from: from.1,
                spread: spread as i32,
                mask_count: if apply_masks { mask_count } else { 0 },
                masks: if apply_masks { packed_masks } else { [[0.0; 4]; MAX_MASKS] },
                ..Default::default()
            });
            self.pass(shader, [Some(from.0), None], Some(&to.0.to), (0.0, 0.0, to.1 .0, to.1 .1));
        };
        const ACROSS: [f32; 2] = [1.0, 0.0];
        const DOWN: [f32; 2] = [0.0, 1.0];
        const START: [f32; 2] = [0.0; 2];
        step(&self.blur, (desktop, screen.into()), screen, (first, all), [p.rect.x - pad, p.rect.y - pad], ACROSS, o.frost, mask_count > 0);
        let ready = if o.frost > 0 {
            step(&self.blur, (&first.from, held(first)), all, (second, all), START, DOWN, o.frost, false);
            second
        } else {
            first
        };
        step(&self.shrink, (&ready.from, held(ready)), all, (small, few), START, START, 0, false);
        step(&self.blur, (&small.from, held(small)), few, (smaller, few), START, ACROSS, o.haze, false);
        step(&self.blur, (&smaller.from, held(smaller)), few, (small, few), START, DOWN, o.haze, false);
        let (on, at) = target()?;
        let mut view = None;
        unsafe { self.device.CreateRenderTargetView(&on, None, Some(&mut view))? };
        self.tell(&Told {
            at: [at.x as f32, at.y as f32],
            half: [wf / 2.0, hf / 2.0],
            patch: all.into(),
            held: held(ready),
            held_small: held(small),
            radius: o.radius,
            bezel: o.bezel,
            inner: o.inner,
            pad,
            zoom: o.zoom,
            lip_inv: o.lip_inv,
            tint: o.tint,
            tint_a: o.tint_a,
            sat: o.sat,
            gain: o.gain,
            bias: o.bias,
            lip: o.lip,
            scale: p.scale.max(0.25),
            bezel_only: bezel_only as i32,
            margin,
            ..Default::default()
        });
        self.pass(&self.bend, [Some(&ready.from), Some(&small.from)], Some(&made(view)?), (at.x as f32, at.y as f32, wf, hf));
        Ok(())
    }

    /// A picture that glass is to lie on instead of the desktop, for `paint`.
    pub fn picture(&self, i: &SharpImage) -> Result<ID3D11ShaderResourceView> {
        let what = D3D11_TEXTURE2D_DESC {
            Width: i.w,
            Height: i.h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        if i.bgra.len() < (i.w * i.h * 4) as usize {
            return Err(E_FAIL.into());
        }
        let data = D3D11_SUBRESOURCE_DATA { pSysMem: i.bgra.as_ptr() as _, SysMemPitch: i.w * 4, SysMemSlicePitch: 0 };
        unsafe {
            let (mut t, mut from) = (None, None);
            self.device.CreateTexture2D(&what, Some(&data), Some(&mut t))?;
            self.device.CreateShaderResourceView(&made(t)?, None, Some(&mut from))?;
            made(from)
        }
    }

    /// Draw it to its pane, and say whether that had to be made first.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&self, pane: &mut Option<Pane>, desktop: &ID3D11ShaderResourceView, screen: (f32, f32), p: &LiquidParams, bezel_only: bool, masks: &[[f32; 4]], margin: f32) -> Result<bool> {
        let size = size(p);
        let fresh = pane.as_ref().is_none_or(|x| x.device != self.device);
        if fresh {
            let surface = self.surfaces.CreateDrawingSurface(Size { Width: size.0 as f32, Height: size.1 as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
            let brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
            brush.SetStretch(CompositionStretch::Fill)?;
            brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
            *pane = Some(Pane { surface, brush, size, device: self.device.clone() });
        }
        let pane = pane.as_mut().unwrap();
        let interop: ICompositionDrawingSurfaceInterop = pane.surface.cast()?;
        if pane.size != size {
            unsafe { interop.Resize(SIZE { cx: size.0, cy: size.1 })? };
            pane.size = size;
        }
        let mut begun = false;
        let done = self.draw(desktop, screen, p, bezel_only, masks, margin, || unsafe {
            let mut at = POINT::default();
            let on = interop.BeginDraw(None, &mut at)?;
            begun = true;
            Ok((on, at))
        });
        // One that is not ended would keep all the others from beginning.
        if begun {
            unsafe { interop.EndDraw()? };
        }
        done.map(|_| fresh)
    }

    /// Ask the card whether two pictures of the desktop differ in `r` outside `masks`. The answer comes later: how many pixels do.
    pub fn compare(&self, a: &ID3D11ShaderResourceView, b: &ID3D11ShaderResourceView, r: RECT, masks: &[[f32; 4]]) -> Result<ID3D11Query> {
        let (mask_count, packed_masks) = pack_masks(masks);
        self.tell(&Told { mask_count, masks: packed_masks, ..Default::default() });
        unsafe {
            let mut q = None;
            self.device.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_OCCLUSION, MiscFlags: 0 }, Some(&mut q))?;
            let q: ID3D11Query = made(q)?;
            self.ctx.Begin(&q);
            self.pass(&self.differ, [Some(a), Some(b)], None, (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32));
            self.ctx.End(&q);
            Ok(q)
        }
    }
}

fn size(p: &LiquidParams) -> (i32, i32) {
    (p.rect.w.round().max(1.0) as i32, p.rect.h.round().max(1.0) as i32)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::liquid::reference;
    use nacho_smooth_shapes::color::rgb;
    use nacho_smooth_shapes::rect;
    use windows::Win32::Foundation::HMODULE;

    pub fn device() -> ID3D11Device {
        let mut d = None;
        unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, None).unwrap() };
        d.unwrap()
    }
    fn texture(d: &ID3D11Device, (w, h): (u32, u32), usage: D3D11_USAGE, bind: i32, access: i32, px: Option<&[u8]>) -> ID3D11Texture2D {
        let what = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage,
            BindFlags: bind as u32,
            CPUAccessFlags: access as u32,
            ..Default::default()
        };
        let data = px.map(|p| D3D11_SUBRESOURCE_DATA { pSysMem: p.as_ptr() as _, SysMemPitch: w * 4, SysMemSlicePitch: 0 });
        let mut t = None;
        unsafe { d.CreateTexture2D(&what, data.as_ref().map(|d| d as _), Some(&mut t)).unwrap() };
        t.unwrap()
    }
    pub fn picture(d: &ID3D11Device, size: (u32, u32), px: &[u8]) -> ID3D11ShaderResourceView {
        let t = texture(d, size, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE.0, 0, Some(px));
        let mut v = None;
        unsafe { d.CreateShaderResourceView(&t, None, Some(&mut v)).unwrap() };
        v.unwrap()
    }
    /// Colours that go over into each other, with hard edges in between.
    fn scene(w: u32, h: u32) -> Vec<u8> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let edge = if (x / 23 + y / 17) % 2 == 0 { 70 } else { 0 };
                [(x * 180 / w + edge) as u8, (y * 180 / h + edge) as u8, ((x + y) * 180 / (w + h) + edge) as u8, 255]
            })
            .collect()
    }

    #[test]
    fn the_card_draws_what_the_processor_does() {
        crate::gfx::tests::queue();
        let gfx = Gfx::new().unwrap();
        let d = device();
        let prism = Prism::new(&gfx, &d).unwrap();
        let (sw, sh) = (900u32, 700u32);
        let px = scene(sw, sh);
        let desktop = picture(&d, (sw, sh), &px);
        for (r, radius) in [(rect(60.0, 600.0, 760.0, 84.0), 27.0), (rect(120.0, 80.0, 640.0, 560.0), 36.0), (rect(700.0, 20.0, 180.0, 300.0), 24.0)] {
            for (dark, blur, tint_t) in [(true, 0.25, 0.42), (false, 0.0, 0.1), (false, 1.0, 0.7)] {
                let p = LiquidParams { rect: r, radius, scale: 1.5, dark, accent: rgb(0x7aa2f7), tint_t, blur, border_boost: 0.5 };
                let (w, h) = (r.w as u32, r.h as u32);
                let to = texture(&d, (w + 9, h + 7), D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0, 0, None);
                prism.draw(&desktop, (sw as f32, sh as f32), &p, false, &[], 0.0, || Ok((to.clone(), POINT { x: 9, y: 7 }))).unwrap();
                let read = texture(&d, (w + 9, h + 7), D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0, None);
                let want = reference(sw, sh, &px, p);
                let (mut sum, mut worst) = (0u64, 0u8);
                unsafe {
                    prism.ctx.CopyResource(&read, &to);
                    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                    prism.ctx.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
                    for (y, line) in want.chunks_exact(w as usize * 4).enumerate() {
                        let got = std::slice::from_raw_parts((m.pData as *const u8).add((y + 7) * m.RowPitch as usize + 9 * 4), line.len());
                        for d in line.iter().zip(got).map(|(a, b)| a.abs_diff(*b)) {
                            (sum, worst) = (sum + d as u64, worst.max(d));
                        }
                    }
                    prism.ctx.Unmap(&read, 0);
                }
                let mean = sum as f64 / want.len() as f64;
                println!("{r:?} dark {dark} blur {blur}: mean {mean:.3}, worst {worst}");
                assert!(mean < 1.5 && worst <= 6, "{r:?} dark {dark} blur {blur}: mean {mean}, worst {worst}");
            }
        }
    }

    #[test]
    fn only_what_differs_counts() {
        crate::gfx::tests::queue();
        let gfx = Gfx::new().unwrap();
        let d = device();
        let prism = Prism::new(&gfx, &d).unwrap();
        let a = scene(200, 100);
        let mut b = a.clone();
        b[(50 * 200 + 120) * 4] ^= 1;
        let (a, b) = (picture(&d, (200, 100), &a), picture(&d, (200, 100), &b));
        let count = |x, y, left, right, masks: &[[f32; 4]]| {
            let q = prism.compare(x, y, RECT { left, top: 10, right, bottom: 90 }, masks).unwrap();
            let mut n = u64::MAX;
            while n == u64::MAX {
                let _ = unsafe { prism.ctx.GetData(&q, Some(&mut n as *mut u64 as _), 8, 0) };
            }
            n
        };
        assert_eq!(count(&a, &a, 0, 200, &[]), 0);
        assert_eq!(count(&a, &b, 0, 110, &[]), 0);
        assert_eq!(count(&a, &b, 100, 200, &[]), 1);
        // Changes inside Nacho Smooth's own masked glass surface must not trigger a repaint loop.
        let mask = [mask_rect(rect(110.0, 40.0, 30.0, 20.0), 3.0)];
        assert_eq!(count(&a, &b, 100, 200, &mask), 0);
    }

    #[test]
    fn bezel_only_excludes_self_pixels_and_refracts_surroundings() {
        crate::gfx::tests::queue();
        let gfx = Gfx::new().unwrap();
        let d = device();
        let prism = Prism::new(&gfx, &d).unwrap();
        let (sw, sh) = (400u32, 240u32);
        let r = rect(100.0, 70.0, 200.0, 100.0);
        let margin = 3.0;
        let mask = [mask_rect(r, margin)];

        // High-contrast vertical stripes outside the glass; completely different fake "self" content inside.
        let build = |inside: [u8; 4]| -> Vec<u8> {
            (0..sw * sh)
                .flat_map(|i| {
                    let (x, y) = (i % sw, i / sw);
                    if (97..303).contains(&x) && (67..173).contains(&y) {
                        inside
                    } else {
                        let v = if (x / 8) % 2 == 0 { 240u8 } else { 15u8 };
                        [v, v, v, 255]
                    }
                })
                .collect()
        };
        let render = |px: &[u8], blur: f32| -> Vec<u8> {
            let desktop = picture(&d, (sw, sh), px);
            let p = LiquidParams { rect: r, radius: 24.0, scale: 1.0, dark: true, accent: rgb(0x7aa2f7), tint_t: 0.25, blur, border_boost: 0.5 };
            let (w, h) = (r.w as u32, r.h as u32);
            let to = texture(&d, (w, h), D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0, 0, None);
            prism.draw(&desktop, (sw as f32, sh as f32), &p, true, &mask, margin, || Ok((to.clone(), POINT::default()))).unwrap();
            let read = texture(&d, (w, h), D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0, None);
            let mut out = vec![0u8; (w * h * 4) as usize];
            unsafe {
                prism.ctx.CopyResource(&read, &to);
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                prism.ctx.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
                for y in 0..h as usize {
                    let src = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4);
                    out[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(src);
                }
                prism.ctx.Unmap(&read, 0);
            }
            out
        };

        for blur in [0.0, 0.5, 1.0] {
            let a = render(&build([0, 0, 0, 255]), blur);
            let b = render(&build([255, 0, 255, 255]), blur);
            assert_eq!(a, b, "self pixels must have zero effect on bezel refraction (blur={blur})");
            // Premultiplied alpha invariant: every RGB channel <= alpha.
            for px in a.chunks_exact(4) {
                assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3], "invalid premultiplied pixel {px:?}");
            }
            // Flat interior must stay transparent so live HostBackdropBrush shows unoccluded windows.
            let center = ((50 * 200 + 100) * 4) as usize;
            assert_eq!(a[center + 3], 0, "interior must be transparent (blur={blur})");
            // Outer curved bezel must be visible and disperse RGB across surrounding stripes.
            let edge_a = a[((50 * 200 + 1) * 4 + 3) as usize];
            assert!(edge_a > 200, "outer bezel must be opaque enough, got alpha={edge_a}");
        }
        // Verify RGB chromatic dispersion from outside stripes on crisp bezel (blur=0).
        let crisp = render(&build([0, 0, 0, 255]), 0.0);
        let mut max_disp = 0i16;
        for y in 20..80 {
            for x in 0..16 {
                let o = (y * 200 + x) * 4;
                max_disp = max_disp.max((crisp[o + 2] as i16 - crisp[o] as i16).abs());
            }
        }
        assert!(max_disp > 5, "expected chromatic dispersion on live bezel from outside stripes, got {max_disp}");
    }

    #[test]
    fn screen_edge_band_never_bleeds_self_pixels() {
        crate::gfx::tests::queue();
        let gfx = Gfx::new().unwrap();
        let d = device();
        let prism = Prism::new(&gfx, &d).unwrap();
        let (sw, sh) = (320u32, 160u32);
        // Full-width bottom band touching left, right, and bottom monitor edges.
        let band = rect(0.0, 110.0, 320.0, 50.0);
        let margin = 3.0;
        let mask = [mask_rect(band, margin)];
        let px: Vec<u8> = (0..sw * sh)
            .flat_map(|i| {
                let y = i / sw;
                if y >= 107 { [255, 0, 255, 255] } else { [0, 180, 0, 255] }
            })
            .collect();
        let desktop = picture(&d, (sw, sh), &px);
        let p = LiquidParams { rect: band, radius: 0.0, scale: 1.0, dark: true, accent: rgb(0x7aa2f7), tint_t: 0.0, blur: 0.5, border_boost: 0.0 };
        let (w, h) = (band.w as u32, band.h as u32);
        let to = texture(&d, (w, h), D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0, 0, None);
        prism.draw(&desktop, (sw as f32, sh as f32), &p, true, &mask, margin, || Ok((to.clone(), POINT::default()))).unwrap();
        let read = texture(&d, (w, h), D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0, None);
        unsafe {
            prism.ctx.CopyResource(&read, &to);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            prism.ctx.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4);
                for px in row.chunks_exact(4) {
                    // Pure green outside -> green channel must never be dominated by magenta (R & B >> G).
                    if px[3] > 20 {
                        assert!(px[1] >= px[0] && px[1] >= px[2], "magenta self-bleed detected at row {y}: {px:?}");
                    }
                }
            }
            prism.ctx.Unmap(&read, 0);
        }
    }
}
