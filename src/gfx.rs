//! Direct3D 11. Draws into a see-through window, or into memory for tests.

use crate::math::*;
use crate::shape::{Image, Shape};
use crate::sim::{Phase, Sticker};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use windows::core::{s, Interface, Result, PCSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::*;

const GRID: usize = 72;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Consts {
    screen: [f32; 4],
    pose: [f32; 4],
    size: [f32; 4],
    peel: [f32; 4],
    peel2: [f32; 4],
    bend: [f32; 4],
    grab: [f32; 4],
    look: [f32; 4],
    misc: [f32; 4],
    now: [f32; 4],
    was: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LineVert {
    pos: [f32; 2],
    col: [f32; 4],
    info: [f32; 4],
}

/// The frozen screen shown while you're circling.
pub struct Page {
    pub image: Option<Arc<Image>>,
    pub wave: V2,
    pub age: f32,
    pub glow: f32,
    pub scale: f32,
}

/// Everything that isn't a sticker.
#[derive(Default)]
pub struct Marks {
    pub lines: Vec<LineVert>,
    pub page: Option<Page>,
    pub time: f32,
    /// Our own mouse pointer, while the real one is hidden.
    pub pointer: Option<V2>,
}

impl Marks {
    /// A strip of white vinyl with round ends.
    pub fn ink(&mut self, path: &[V2], width: f32, alpha: f32) {
        // Mouse points come in steps. Average them so the line flows, but keep
        // the tip exactly on the cursor.
        let mut pts: Vec<V2> = vec![];
        for p in path {
            if pts.last().is_none_or(|q| (*q - *p).len() > 1.0) {
                pts.push(*p);
            }
        }
        for _ in 0..3 {
            let old = pts.clone();
            for i in 1..old.len().saturating_sub(1) {
                pts[i] = (old[i - 1] + old[i] * 2.0 + old[i + 1]) * 0.25;
            }
        }
        let half = width * 0.5;
        let reach = half + width * 1.5;
        let normal = |i: usize| {
            let t = (pts[(i + 1).min(pts.len() - 1)] - pts[i.saturating_sub(1)]).norm();
            v2(-t.y, t.x)
        };
        let vert = |p: V2, off: V2, uv: V2, at: f32| {
            let q = p + off;
            LineVert { pos: [q.x, q.y], col: [at, 0.0, 0.0, alpha], info: [uv.x, uv.y, half, reach] }
        };
        let mut at = 0.0;
        for i in 0..pts.len().saturating_sub(1) {
            let l = (pts[i + 1] - pts[i]).len();
            let v = |j: usize, side: f32, at: f32| {
                vert(pts[j], normal(j) * (side * reach), v2(side * reach, 0.0), at)
            };
            let (p, q) = (v(i, -1.0, at), v(i, 1.0, at));
            let (r, t) = (v(i + 1, -1.0, at + l), v(i + 1, 1.0, at + l));
            self.lines.extend([p, q, r, r, q, t]);
            at += l;
        }
        // Half discs on both ends. A lone dot gets two halves of one circle.
        let n = pts.len() - 1;
        let first = if n > 0 { (pts[0] - pts[1]).norm() } else { v2(1.0, 0.0) };
        let last = if n > 0 { (pts[n] - pts[n - 1]).norm() } else { v2(-1.0, 0.0) };
        for (p, d, at) in [(pts[0], first, 0.0), (pts[n], last, at)] {
            let side = v2(-d.y, d.x);
            let v = |x: f32, y: f32| vert(p, (side * x + d * y) * reach, v2(x * reach, y * reach), at);
            let (a, b, c, e) = (v(-1.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(-1.0, 1.0));
            self.lines.extend([a, b, c, a, c, e]);
        }
    }
}

/// Something uploaded, and the thing it came from. Holding on to both means the
/// address can't be reused by something else.
struct Upload<T> {
    _from: Arc<T>,
    view: ID3D11ShaderResourceView,
    used: bool,
}
type Uploads<T> = HashMap<*const T, Upload<T>>;

/// Seconds a frame gets to be drawn before Windows needs it.
const HEAD_START: f32 = 0.004;

struct Present {
    chain: IDXGISwapChain2,
    wait: HANDLE,
    timer: HANDLE,
    /// Which frame was drawn from a mouse position read when.
    sent: VecDeque<(u32, i64)>,
    _dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

pub struct Gfx {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    size: (u32, u32),
    origin: V2,
    msaa: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    dsv: ID3D11DepthStencilView,
    out: Option<ID3D11Texture2D>,
    present: Option<Present>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    line_vs: ID3D11VertexShader,
    line_ps: ID3D11PixelShader,
    line_layout: ID3D11InputLayout,
    cb: ID3D11Buffer,
    grid_vb: ID3D11Buffer,
    grid_ib: ID3D11Buffer,
    cull: [ID3D11RasterizerState; 3],
    depth: [ID3D11DepthStencilState; 2],
    blend: ID3D11BlendState,
    sampler: ID3D11SamplerState,
    faces: Uploads<Image>,
    shapes: Uploads<Shape>,
    page_vs: ID3D11VertexShader,
    page_ps: ID3D11PixelShader,
    arrow_vs: ID3D11VertexShader,
    arrow_ps: ID3D11PixelShader,
    /// The picture, where its tip is, and its size.
    arrow: Option<(ID3D11ShaderResourceView, V2, V2)>,
    page: Option<(Arc<Image>, ID3D11ShaderResourceView)>,
}

/// Compiling takes most of a second, so do it once, not again every time the
/// screens change.
fn compile(entry: PCSTR, target: PCSTR) -> Vec<u8> {
    static DONE: Mutex<Vec<(Vec<u8>, Vec<u8>)>> = Mutex::new(Vec::new());
    let name = unsafe { entry.as_bytes() }.to_vec();
    let mut done = DONE.lock().unwrap();
    if let Some((_, code)) = done.iter().find(|(n, _)| *n == name) {
        return code.clone();
    }
    let code = compile_now(entry, target);
    done.push((name, code.clone()));
    code
}

fn compile_now(entry: PCSTR, target: PCSTR) -> Vec<u8> {
    let src = include_str!("shader.hlsl");
    let (mut code, mut err) = (None, None);
    unsafe {
        let r = D3DCompile(
            src.as_ptr() as _,
            src.len(),
            s!("shader.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut err),
        );
        let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
        if r.is_err() {
            let msg = err.as_ref().map(bytes).unwrap_or_default();
            panic!("shader: {}", String::from_utf8_lossy(&msg));
        }
        bytes(&code.unwrap())
    }
}

/// Run a D3D "create" call that fills in an Option.
fn made<T>(f: impl FnOnce(*mut Option<T>) -> Result<()>) -> Result<T> {
    let mut out = None;
    f(&mut out)?;
    Ok(out.unwrap())
}

impl Gfx {
    pub fn new(window: Option<HWND>, origin: V2, size: (u32, u32)) -> Result<Gfx> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )?;
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());

            let vs_code = compile(s!("vs"), s!("vs_5_0"));
            let ps_code = compile(s!("ps"), s!("ps_5_0"));
            let lvs_code = compile(s!("line_vs"), s!("vs_5_0"));
            let lps_code = compile(s!("line_ps"), s!("ps_5_0"));
            let pvs_code = compile(s!("page_vs"), s!("vs_5_0"));
            let pps_code = compile(s!("page_ps"), s!("ps_5_0"));
            let avs_code = compile(s!("arrow_vs"), s!("vs_5_0"));
            let aps_code = compile(s!("arrow_ps"), s!("ps_5_0"));
            let el = |name, format, offset| D3D11_INPUT_ELEMENT_DESC {
                SemanticName: name,
                Format: format,
                AlignedByteOffset: offset,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                ..Default::default()
            };

            let mut verts = Vec::with_capacity((GRID + 1) * (GRID + 1));
            for y in 0..=GRID {
                for x in 0..=GRID {
                    verts.push([x as f32 / GRID as f32, y as f32 / GRID as f32]);
                }
            }
            let mut idx: Vec<u32> = Vec::with_capacity(GRID * GRID * 6);
            for y in 0..GRID as u32 {
                for x in 0..GRID as u32 {
                    let a = y * (GRID as u32 + 1) + x;
                    let b = a + GRID as u32 + 1;
                    idx.extend([a, a + 1, b, b, a + 1, b + 1]);
                }
            }
            let fixed = |data: *const std::ffi::c_void, bytes: usize, bind: D3D11_BIND_FLAG| {
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: bytes as u32,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: bind.0 as u32,
                    ..Default::default()
                };
                let init = D3D11_SUBRESOURCE_DATA { pSysMem: data, ..Default::default() };
                made(|o| dev.CreateBuffer(&desc, Some(&init), Some(o)))
            };
            let raster = |cull| {
                let d = D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: cull,
                    MultisampleEnable: true.into(),
                    ..Default::default()
                };
                made(|o| dev.CreateRasterizerState(&d, Some(o)))
            };
            let depth = |on: bool| {
                let d = D3D11_DEPTH_STENCIL_DESC {
                    DepthEnable: on.into(),
                    DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D11_COMPARISON_LESS_EQUAL,
                    ..Default::default()
                };
                made(|o| dev.CreateDepthStencilState(&d, Some(o)))
            };
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let samp = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Consts>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };

            let (msaa, rtv, dsv) = targets(&dev, size)?;
            let (present, out) = match window {
                Some(hwnd) => (Some(attach(&dev, hwnd, size)?), None),
                None => {
                    let d = tex_desc(size, 1, D3D11_BIND_RENDER_TARGET, FORMAT);
                    (None, Some(made(|o| dev.CreateTexture2D(&d, None, Some(o)))?))
                }
            };

            Ok(Gfx {
                vs: made(|o| dev.CreateVertexShader(&vs_code, None, Some(o)))?,
                ps: made(|o| dev.CreatePixelShader(&ps_code, None, Some(o)))?,
                layout: made(|o| {
                    dev.CreateInputLayout(&[el(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0)], &vs_code, Some(o))
                })?,
                line_vs: made(|o| dev.CreateVertexShader(&lvs_code, None, Some(o)))?,
                line_ps: made(|o| dev.CreatePixelShader(&lps_code, None, Some(o)))?,
                line_layout: made(|o| {
                    let e = [
                        el(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0),
                        el(s!("COLOR"), DXGI_FORMAT_R32G32B32A32_FLOAT, 8),
                        el(s!("TEXCOORD"), DXGI_FORMAT_R32G32B32A32_FLOAT, 24),
                    ];
                    dev.CreateInputLayout(&e, &lvs_code, Some(o))
                })?,
                cb: made(|o| dev.CreateBuffer(&cb_desc, None, Some(o)))?,
                grid_vb: fixed(verts.as_ptr() as _, verts.len() * 8, D3D11_BIND_VERTEX_BUFFER)?,
                grid_ib: fixed(idx.as_ptr() as _, idx.len() * 4, D3D11_BIND_INDEX_BUFFER)?,
                cull: [raster(D3D11_CULL_NONE)?, raster(D3D11_CULL_BACK)?, raster(D3D11_CULL_FRONT)?],
                depth: [depth(false)?, depth(true)?],
                blend: made(|o| dev.CreateBlendState(&blend, Some(o)))?,
                sampler: made(|o| dev.CreateSamplerState(&samp, Some(o)))?,
                faces: HashMap::new(),
                shapes: HashMap::new(),
                page_vs: made(|o| dev.CreateVertexShader(&pvs_code, None, Some(o)))?,
                page_ps: made(|o| dev.CreatePixelShader(&pps_code, None, Some(o)))?,
                arrow_vs: made(|o| dev.CreateVertexShader(&avs_code, None, Some(o)))?,
                arrow_ps: made(|o| dev.CreatePixelShader(&aps_code, None, Some(o)))?,
                arrow: None,
                page: None,
                msaa,
                rtv,
                dsv,
                out,
                present,
                size,
                origin,
                dev,
                ctx,
            })
        }
    }

    fn texture(
        &self,
        size: (u32, u32),
        fmt: DXGI_FORMAT,
        data: *const std::ffi::c_void,
        pitch: u32,
    ) -> Result<ID3D11ShaderResourceView> {
        unsafe {
            let d = tex_desc(size, 1, D3D11_BIND_SHADER_RESOURCE, fmt);
            let init = D3D11_SUBRESOURCE_DATA { pSysMem: data, SysMemPitch: pitch, ..Default::default() };
            let t: ID3D11Texture2D = made(|o| self.dev.CreateTexture2D(&d, Some(&init), Some(o)))?;
            made(|o| self.dev.CreateShaderResourceView(&t, None, Some(o)))
        }
    }

    /// A picture with smaller copies of itself, so a small sticker doesn't shimmer.
    fn shrinkable(&self, size: (u32, u32), img: &Image) -> Result<ID3D11ShaderResourceView> {
        unsafe {
            let bind = D3D11_BIND_FLAG(D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0);
            let d = D3D11_TEXTURE2D_DESC { MipLevels: 0, MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32, ..tex_desc(size, 1, bind, FORMAT) };
            let t: ID3D11Texture2D = made(|o| self.dev.CreateTexture2D(&d, None, Some(o)))?;
            self.ctx.UpdateSubresource(&t, 0, None, img.px.as_ptr() as _, size.0 * 4, 0);
            let view: ID3D11ShaderResourceView = made(|o| self.dev.CreateShaderResourceView(&t, None, Some(o)))?;
            self.ctx.GenerateMips(&view);
            Ok(view)
        }
    }

    /// Make sure both halves of a sticker are on the graphics card.
    fn load(&mut self, shape: &Arc<Shape>, face: &Arc<Image>) -> Result<()> {
        let key = Arc::as_ptr(face);
        if !self.faces.contains_key(&key) {
            let size = (face.w as u32, face.h as u32);
            let view = self.shrinkable(size, face)?;
            self.faces.insert(key, Upload { _from: face.clone(), view, used: true });
        }
        self.faces.get_mut(&key).unwrap().used = true;
        let key = Arc::as_ptr(shape);
        if !self.shapes.contains_key(&key) {
            let size = (shape.w as u32, shape.h as u32);
            let field: Vec<i16> = shape.sdf.iter().map(|d| (d / 256.0 * 32767.0).clamp(-32767.0, 32767.0) as i16).collect();
            let view = self.texture(size, DXGI_FORMAT_R16_SNORM, field.as_ptr() as _, size.0 * 2)?;
            self.shapes.insert(key, Upload { _from: shape.clone(), view, used: true });
        }
        self.shapes.get_mut(&key).unwrap().used = true;
        Ok(())
    }

    /// Draw one frame. `marks` go underneath the stickers.
    pub fn draw(&mut self, stickers: &[Sticker], marks: &Marks, time: f32) -> Result<()> {
        self.faces.values_mut().for_each(|u| u.used = false);
        self.shapes.values_mut().for_each(|u| u.used = false);
        for s in stickers {
            self.load(&s.shape, &s.face)?;
            if let Some(w) = &s.was {
                self.load(&w.shape, &w.face)?;
            }
        }
        self.faces.retain(|_, u| u.used);
        self.shapes.retain(|_, u| u.used);
        unsafe {
            let c = &self.ctx.clone();
            c.ClearRenderTargetView(&self.rtv, &[0.0; 4]);
            c.OMSetRenderTargets(Some(&[Some(self.rtv.clone())]), &self.dsv);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: self.size.0 as f32,
                Height: self.size.1 as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            c.OMSetBlendState(&self.blend, None, u32::MAX);
            c.OMSetDepthStencilState(&self.depth[0], 0);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));

            self.draw_page(marks)?;
            self.draw_marks(marks)?;

            c.IASetInputLayout(&self.layout);
            c.IASetVertexBuffers(0, 1, Some(&Some(self.grid_vb.clone())), Some(&8), Some(&0));
            c.IASetIndexBuffer(&self.grid_ib, DXGI_FORMAT_R32_UINT, 0);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(&self.ps, None);
            for s in stickers {
                self.draw_sticker(s, time);
            }
            self.draw_pointer(marks)?;
            self.finish()
        }
    }

    unsafe fn draw_pointer(&mut self, marks: &Marks) -> Result<()> {
        let Some(at) = marks.pointer else { return Ok(()) };
        if self.arrow.is_none() {
            let Some((img, tip)) = crate::pointer::arrow() else { return Ok(()) };
            let size = (img.w as u32, img.h as u32);
            let view = self.texture(size, FORMAT, img.px.as_ptr() as _, size.0 * 4)?;
            self.arrow = Some((view, tip, v2(img.w as f32, img.h as f32)));
        }
        let (view, tip, size) = self.arrow.as_ref().unwrap();
        let lo = at - *tip - self.origin;
        let c = &self.ctx;
        let consts = Consts { screen: self.screen(), pose: [lo.x, lo.y, size.x, size.y], ..Default::default() };
        c.UpdateSubresource(&self.cb, 0, None, &consts as *const _ as _, 0, 0);
        c.RSSetState(&self.cull[0]);
        c.IASetInputLayout(None);
        c.PSSetShaderResources(0, Some(&[Some(view.clone())]));
        c.VSSetShader(&self.arrow_vs, None);
        c.PSSetShader(&self.arrow_ps, None);
        c.Draw(6, 0);
        Ok(())
    }

    unsafe fn draw_page(&mut self, marks: &Marks) -> Result<()> {
        let Some(p) = &marks.page else {
            self.page = None;
            return Ok(());
        };
        let Some(img) = &p.image else { return Ok(()) };
        if !self.page.as_ref().is_some_and(|(have, _)| Arc::ptr_eq(have, img)) {
            let size = (img.w as u32, img.h as u32);
            self.page = Some((img.clone(), self.texture(size, FORMAT, img.px.as_ptr() as _, size.0 * 4)?));
        }
        let c = &self.ctx;
        let consts = Consts {
            screen: self.screen(),
            pose: [p.wave.x, p.wave.y, p.age, p.scale],
            look: [0.0, 0.0, p.glow, 0.0],
            misc: [0.0, marks.time, 0.0, 0.0],
            ..Default::default()
        };
        c.UpdateSubresource(&self.cb, 0, None, &consts as *const _ as _, 0, 0);
        c.RSSetState(&self.cull[0]);
        c.IASetInputLayout(None);
        c.PSSetShaderResources(0, Some(&[Some(self.page.as_ref().unwrap().1.clone())]));
        c.VSSetShader(&self.page_vs, None);
        c.PSSetShader(&self.page_ps, None);
        c.Draw(3, 0);
        Ok(())
    }

    unsafe fn draw_marks(&self, marks: &Marks) -> Result<()> {
        if marks.lines.is_empty() {
            return Ok(());
        }
        let c = &self.ctx;
        let consts = Consts { screen: self.screen(), misc: [0.0, marks.time, 0.0, 0.0], ..Default::default() };
        c.UpdateSubresource(&self.cb, 0, None, &consts as *const _ as _, 0, 0);
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of_val(&marks.lines[..]) as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
            ..Default::default()
        };
        let init = D3D11_SUBRESOURCE_DATA { pSysMem: marks.lines.as_ptr() as _, ..Default::default() };
        let vb: ID3D11Buffer = made(|o| self.dev.CreateBuffer(&desc, Some(&init), Some(o)))?;
        c.RSSetState(&self.cull[0]);
        c.IASetInputLayout(&self.line_layout);
        c.IASetVertexBuffers(0, 1, Some(&Some(vb)), Some(&(size_of::<LineVert>() as u32)), Some(&0));
        c.VSSetShader(&self.line_vs, None);
        c.PSSetShader(&self.line_ps, None);
        c.Draw(marks.lines.len() as u32, 0);
        Ok(())
    }

    fn screen(&self) -> [f32; 4] {
        [self.size.0 as f32, self.size.1 as f32, self.origin.x, self.origin.y]
    }

    unsafe fn draw_sticker(&self, s: &Sticker, time: f32) {
        let c = &self.ctx;
        let face = |f: &Arc<Image>| Some(self.faces[&Arc::as_ptr(f)].view.clone());
        let field = |f: &Arc<Shape>| Some(self.shapes[&Arc::as_ptr(f)].view.clone());
        let mut views = [face(&s.face), field(&s.shape), None, None];
        let mut quad = v2(s.shape.w as f32, s.shape.h as f32);
        let now = [quad.x, quad.y, s.was.as_ref().map_or(1.0, |w| w.t.clamp(0.0, 1.0)), 0.0];
        let mut was = [1.0, 1.0, 0.0, 0.0];
        if let Some(w) = &s.was {
            views[2] = face(&w.face);
            views[3] = field(&w.shape);
            // Big enough for both of them.
            let (ww, wh) = (w.shape.w as f32, w.shape.h as f32);
            quad = v2(quad.x.max(ww + w.off.x.abs() * 2.0), quad.y.max(wh + w.off.y.abs() * 2.0));
            was = [ww, wh, w.off.x, w.off.y];
        }
        c.PSSetShaderResources(0, Some(&views));
        let (mut lo, _) = s.shape.extent(s.peel_dir);
        if let Some(w) = &s.was {
            // The old outline may reach further. Folding starts at whichever is showing.
            let old = w.shape.extent(s.peel_dir).0 + w.off.dot(s.peel_dir);
            let t = if s.peel.x < 1.0 { 0.0 } else { w.t.clamp(0.0, 1.0) };
            lo = lerp(old.min(lo), lo, t);
        }
        let (sin, cos) = s.angle.sin_cos();
        let moving = (s.lift.x / 46.0).clamp(0.0, 1.0).max((s.peel.x / 120.0).min(1.0) * s.peel_mix);
        let base = Consts {
            screen: self.screen(),
            pose: [s.pos.x, s.pos.y, cos, sin],
            size: [quad.x, quad.y, s.lift.x, s.shape.border],
            peel: [s.peel_dir.x, s.peel_dir.y, lo + s.peel.x, s.curl_r],
            peel2: [s.peel_mix, s.curl, s.squash.x, s.roll.clamp(0.0, 1.0)],
            bend: [s.bend.x, s.bend.y, s.ripple, s.ripple_phase],
            grab: [s.grab.x, s.grab.y, s.roll_line, (s.id % 97) as f32 * 1.7],
            look: [s.bubbles, s.wear, s.opacity, lerp(0.055, 0.16, moving)],
            misc: [0.0, time, s.zoom, s.shine],
            now,
            was,
        };
        let pass = |mode: f32, cull: usize, tweak: &dyn Fn(&mut Consts)| {
            let mut k = base;
            k.misc[0] = mode;
            tweak(&mut k);
            c.UpdateSubresource(&self.cb, 0, None, &k as *const _ as _, 0, 0);
            c.RSSetState(&self.cull[cull]);
            c.DrawIndexed((GRID * GRID * 6) as u32, 0, 0);
        };

        if let Some((at, t)) = s.left_from {
            if t > 0.0 {
                pass(2.0, 0, &|k| {
                    k.pose = [at.x, at.y, 1.0, 0.0];
                    k.look[2] = t;
                    k.misc[2] = 1.0;
                });
            }
        }
        if s.roll > 0.002 {
            // A roll overlaps itself many times, so let depth sort it out.
            pass(0.0, 0, &|_| {});
            c.ClearDepthStencilView(&self.dsv, D3D11_CLEAR_DEPTH.0, 1.0, 0);
            c.OMSetDepthStencilState(&self.depth[1], 0);
            pass(1.0, 0, &|_| {});
            c.OMSetDepthStencilState(&self.depth[0], 0);
            return;
        }
        // Printed side first, then whatever has folded over on top of it.
        pass(0.0, 0, &|_| {});
        pass(1.0, 1, &|_| {});
        if s.phase != Phase::Stuck || s.peel.x > 1.0 || s.peel_mix < 0.99 {
            pass(3.0, 2, &|_| {});
            pass(1.0, 2, &|_| {});
        }
    }

    unsafe fn finish(&self) -> Result<()> {
        let c = &self.ctx;
        match &self.present {
            Some(p) => {
                let back: ID3D11Texture2D = p.chain.GetBuffer(0)?;
                c.ResolveSubresource(&back, 0, &self.msaa, 0, FORMAT);
                p.chain.Present(1, DXGI_PRESENT(0)).ok()
            }
            None => {
                c.ResolveSubresource(self.out.as_ref().unwrap(), 0, &self.msaa, 0, FORMAT);
                Ok(())
            }
        }
    }

    /// Sleep until just before Windows puts the next frame together. The later
    /// the mouse is read, the less everything trails behind it.
    pub fn wait(&self) {
        let Some(p) = &self.present else { return };
        unsafe {
            WaitForSingleObjectEx(p.wait, 100, true);
            let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
            if DwmGetCompositionTimingInfo(HWND::default(), &mut t).is_err() {
                return;
            }
            let (vsync, every, now) = (t.qpcVBlank as i64, t.qpcRefreshPeriod as i64, ticks());
            if every <= 0 {
                return;
            }
            let left = every - (now - vsync).rem_euclid(every);
            let nap = left - (HEAD_START * ticks_a_second() as f32) as i64;
            if nap > 0 {
                // In steps of 100 ns. Negative means "from now".
                let due = -(nap as f64 * 1e7 / ticks_a_second() as f64) as i64;
                if SetWaitableTimer(p.timer, &due, 0, None, None, false).is_ok() {
                    WaitForSingleObject(p.timer, 40);
                }
            }
        }
    }

    /// Call right after `draw`, with the moment the mouse was read. Gives how long
    /// it took, in seconds, for an earlier frame to reach the screen.
    pub fn lag(&mut self, read: i64) -> Option<f32> {
        let p = self.present.as_mut()?;
        unsafe {
            p.sent.push_back((p.chain.GetLastPresentCount().ok()?, read));
            if p.sent.len() > 16 {
                p.sent.pop_front();
            }
            let mut s = DXGI_FRAME_STATISTICS::default();
            p.chain.GetFrameStatistics(&mut s).ok()?;
            let at = p.sent.iter().position(|(n, _)| *n == s.PresentCount)?;
            let (_, read) = p.sent[at];
            p.sent.drain(..=at);
            Some((s.SyncQPCTime - read) as f32 / ticks_a_second() as f32)
        }
    }

    /// Read the last frame back (offscreen only). BGRA, premultiplied.
    pub fn read(&self) -> Result<Image> {
        let src = self.out.as_ref().expect("offscreen only");
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        unsafe {
            let mut d = tex_desc(self.size, 1, D3D11_BIND_FLAG(0), FORMAT);
            d.Usage = D3D11_USAGE_STAGING;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let t: ID3D11Texture2D = made(|o| self.dev.CreateTexture2D(&d, None, Some(o)))?;
            self.ctx.CopyResource(&t, src);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut px = vec![0u8; w * h * 4];
            for y in 0..h {
                let row = (m.pData as *const u8).add(y * m.RowPitch as usize);
                std::ptr::copy_nonoverlapping(row, px[y * w * 4..].as_mut_ptr(), w * 4);
            }
            self.ctx.Unmap(&t, 0);
            Ok(Image { w, h, px })
        }
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        if let Some(p) = &self.present {
            unsafe {
                let _ = CloseHandle(p.wait);
                let _ = CloseHandle(p.timer);
            }
        }
    }
}

pub fn ticks() -> i64 {
    let mut t = 0;
    let _ = unsafe { QueryPerformanceCounter(&mut t) };
    t
}

fn ticks_a_second() -> i64 {
    let mut t = 0;
    let _ = unsafe { QueryPerformanceFrequency(&mut t) };
    t.max(1)
}

fn tex_desc(size: (u32, u32), samples: u32, bind: D3D11_BIND_FLAG, format: DXGI_FORMAT) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: samples, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind.0 as u32,
        ..Default::default()
    }
}

fn targets(
    dev: &ID3D11Device,
    size: (u32, u32),
) -> Result<(ID3D11Texture2D, ID3D11RenderTargetView, ID3D11DepthStencilView)> {
    unsafe {
        let d = tex_desc(size, 4, D3D11_BIND_RENDER_TARGET, FORMAT);
        let color: ID3D11Texture2D = made(|o| dev.CreateTexture2D(&d, None, Some(o)))?;
        let d = tex_desc(size, 4, D3D11_BIND_DEPTH_STENCIL, DXGI_FORMAT_D32_FLOAT);
        let depth: ID3D11Texture2D = made(|o| dev.CreateTexture2D(&d, None, Some(o)))?;
        let rtv = made(|o| dev.CreateRenderTargetView(&color, None, Some(o)))?;
        let dsv = made(|o| dev.CreateDepthStencilView(&depth, None, Some(o)))?;
        Ok((color, rtv, dsv))
    }
}

fn attach(dev: &ID3D11Device, hwnd: HWND, size: (u32, u32)) -> Result<Present> {
    unsafe {
        let dxgi: IDXGIDevice = dev.cast()?;
        let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
        let d = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            // One on screen, one on its way, one to draw on. With two, Present
            // blocks for a whole frame after the mouse was read.
            BufferCount: 3,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
            ..Default::default()
        };
        let chain: IDXGISwapChain2 = factory.CreateSwapChainForComposition(dev, &d, None)?.cast()?;
        chain.SetMaximumFrameLatency(1)?;
        let wait = chain.GetFrameLatencyWaitableObject();
        let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
        let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
        let visual = dcomp.CreateVisual()?;
        visual.SetContent(&chain)?;
        target.SetRoot(&visual)?;
        dcomp.Commit()?;
        let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)?;
        Ok(Present { chain, wait, timer, sent: VecDeque::new(), _dcomp: dcomp, _target: target, _visual: visual })
    }
}
