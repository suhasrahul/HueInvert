//! Direct3D 11 device + the hue-preserving invert shader (port of InvertRenderer.swift).
//!
//! Hue-preserving inversion flips HSL lightness while keeping hue and saturation:
//!   rgb' = rgb + (1 - max(rgb) - min(rgb))
//! White <-> black, greys mirror, and a red stays red (unlike a plain 1 - rgb invert).
//!
//! "Keep pictures original": a compute pass classifies 4×4-pixel cells (see pictures.rs),
//! the CPU turns that into up to 16 picture rectangles, and the pixel shader leaves pixels
//! inside them untouched.

use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::core::{Interface, PCSTR, Result, s};

use crate::pictures::{CELL, Grid, MAX_RECTS, PictureFinder};

const SHADER: &str = r#"
Texture2D    tex : register(t0);
SamplerState smp : register(s0);
// crop = (u0, v0, du, dv); opts.x = strength, opts.y = rect count;
// rects = pictures to keep, (x0, y0, x1, y1) in content-relative 0..1
cbuffer Params : register(b0) { float4 crop; float4 opts; float4 rects[16]; };

struct VOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; float2 local : TEXCOORD1; };

VOut vmain(uint id : SV_VertexID) {
    // triangle strip: 0 = top-left, 1 = top-right, 2 = bottom-left, 3 = bottom-right
    float2 t = float2(id & 1, (id >> 1) & 1);
    VOut o;
    o.pos = float4(t.x * 2.0 - 1.0, 1.0 - t.y * 2.0, 0.0, 1.0);
    o.uv  = crop.xy + t * crop.zw;
    o.local = t;
    return o;
}

float4 pmain(VOut i) : SV_Target {
    float4 c = tex.Sample(smp, i.uv);
    uint n = (uint)opts.y;
    [loop] for (uint k = 0; k < n; k++) {
        float4 r = rects[k];
        if (all(i.local >= r.xy) && all(i.local < r.zw)) return c;   // picture: keep as is
    }
    if (c.a <= 0.0) return float4(0, 0, 0, 0);
    float3 rgb = c.rgb / c.a;                                 // un-premultiply
    float mx = max(rgb.r, max(rgb.g, rgb.b));
    float mn = min(rgb.r, min(rgb.g, rgb.b));
    float3 inv = saturate(rgb + (1.0 - mx - mn));
    rgb = lerp(rgb, inv, opts.x);
    return float4(rgb * c.a, c.a);                            // re-premultiply
}
"#;

/// Per-cell analysis for "keep pictures original" (cs_5_0, needs feature level 11).
/// Output (raw buffer, n = cells): [class u32 × n][vertical edges 4×u8 × n][horizontal edges 4×u8 × n]
const CLASSIFY: &str = r#"
Texture2D<float4> src : register(t0);
RWByteAddressBuffer outBuf : register(u0);
cbuffer CParams : register(b0) { uint2 cells; uint2 size; uint evOffset; uint ehOffset; uint2 pad; };

float3 px(int2 p) {
    p = clamp(p, int2(0, 0), int2(size) - 1);
    float4 c = src.Load(int3(p, 0));
    return c.a > 0.0 ? c.rgb / c.a : float3(0, 0, 0);
}
float lum(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
float diff(float3 a, float3 b) { float3 d = abs(a - b); return max(d.r, max(d.g, d.b)); }

[numthreads(8, 8, 1)]
void classify(uint3 id : SV_DispatchThreadID) {
    if (id.x >= cells.x || id.y >= cells.y) return;
    int2 base = int2(id.xy) * 4;

    // pass 1 over the 8×8 neighbourhood: luminance range + its darkest / brightest colours
    float lmin = 2.0, lmax = -1.0, lsum = 0.0;
    float3 cmin = 0, cmax = 0;
    [loop] for (int i = 0; i < 64; i++) {
        float3 c = px(base + int2(i & 7, i >> 3));
        float l = lum(c);
        lsum += l;
        if (l < lmin) { lmin = l; cmin = c; }
        if (l > lmax) { lmax = l; cmax = c; }
    }

    // 0 flat bright, 1 flat dark, 2 text / crisp UI, 3 photo-like, 4 mixed
    uint cls;
    float contrast = lmax - lmin;
    if (contrast < 0.06) {
        cls = (lsum / 64.0 < 0.35) ? 1 : 0;
    } else {
        // Text is two colours plus anti-aliasing between them: pixels sit near the extremes
        // and on the line between them. Photos have mid-tones and colours off that line.
        float3 axis = cmax - cmin;
        float len2 = max(dot(axis, axis), 1e-5);
        uint ext = 0, off = 0;
        [loop] for (int j = 0; j < 64; j++) {
            float3 c = px(base + int2(j & 7, j >> 3));
            float l = lum(c);
            if (abs(l - lmin) < 0.15 * contrast || abs(l - lmax) < 0.15 * contrast) ext++;
            float t = saturate(dot(c - cmin, axis) / len2);
            if (length(c - (cmin + t * axis)) > 0.1) off++;
        }
        float e = ext / 64.0, o = off / 64.0;
        if (e >= 0.6 && o < 0.15) cls = 2;
        else if (e < 0.5 && (o > 0.15 || e < 0.35)) cls = 3;
        else cls = 4;
    }

    // edge strength along this cell's 4 pixel columns / rows (for pixel-exact borders)
    uint ev = 0, eh = 0;
    [unroll] for (int k = 0; k < 4; k++) {
        float sv = 0, sh = 0;
        [unroll] for (int r = 0; r < 4; r++) {
            sv += diff(px(base + int2(k, r)), px(base + int2(k - 1, r)));
            sh += diff(px(base + int2(r, k)), px(base + int2(r, k - 1)));
        }
        ev |= min(255u, (uint)(sv * 63.75)) << (8 * k);
        eh |= min(255u, (uint)(sh * 63.75)) << (8 * k);
    }

    uint idx = id.y * cells.x + id.x;
    outBuf.Store(idx * 4, cls);
    outBuf.Store(evOffset + idx * 4, ev);
    outBuf.Store(ehOffset + (id.x * cells.y + id.y) * 4, eh);
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    crop: [f32; 4],
    opts: [f32; 4],
    rects: [[f32; 4]; MAX_RECTS],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ClassifyParams {
    cells: [u32; 2],
    size: [u32; 2],
    ev_offset: u32,
    eh_offset: u32,
    pad: [u32; 2],
}

/// Per-window state for picture detection (GPU buffers sized to the window + the tracker).
#[derive(Default)]
pub struct Analyzer {
    finder: PictureFinder,
    cells: (u32, u32),
    buffer: Option<ID3D11Buffer>,
    uav: Option<ID3D11UnorderedAccessView>,
    staging: Option<ID3D11Buffer>,
    cls: Vec<u8>,
    ev: Vec<u8>,
    eh: Vec<u8>,
}

/// One device shared by every inverted window. It's multithread-protected because each
/// capture delivers frames on its own thread-pool thread.
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub winrt_device: IDirect3DDevice,
    pub dxgi_factory: IDXGIFactory2,
    pub dcomp: IDCompositionDevice,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cbuffer: ID3D11Buffer,
    /// None below feature level 11 (no compute shaders): pictures just invert too.
    classify: Option<(ID3D11ComputeShader, ID3D11Buffer)>,
    /// The immediate context is shared; a whole draw sequence must not interleave.
    render_lock: std::sync::Mutex<()>,
}

// D3D11 objects are free-threaded once the device is multithread-protected; DComp is only
// touched from the UI thread.
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

fn compile(source: &str, entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code = None;
    let mut errors = None;
    let hr = unsafe {
        D3DCompile(
            source.as_ptr() as *const _,
            source.len(),
            s!("hueinvert.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = hr {
        if let Some(errors) = errors {
            let msg =
                unsafe { std::slice::from_raw_parts(errors.GetBufferPointer() as *const u8, errors.GetBufferSize()) };
            crate::log(&format!("shader compile failed: {}", String::from_utf8_lossy(msg)));
        }
        return Err(e);
    }
    Ok(code.unwrap())
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize()) }
}

impl Gpu {
    pub fn new() -> Result<Self> {
        let levels = [
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];
        let mut device = None;
        let mut context = None;
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        let mut result = Err(windows::core::Error::empty());
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            result = unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    flags,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            if result.is_ok() {
                break;
            }
        }
        result?;
        let device: ID3D11Device = device.unwrap();
        let context: ID3D11DeviceContext = context.unwrap();

        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            unsafe {
                let _ = mt.SetMultithreadProtected(true);
            }
        }

        let dxgi_device: IDXGIDevice = device.cast()?;
        let winrt_device: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)? }.cast()?;
        let adapter = unsafe { dxgi_device.GetAdapter()? };
        let dxgi_factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };
        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };

        let vs_blob = compile(SHADER, s!("vmain"), s!("vs_4_0"))?;
        let ps_blob = compile(SHADER, s!("pmain"), s!("ps_4_0"))?;
        let mut vs = None;
        let mut ps = None;
        unsafe {
            device.CreateVertexShader(blob_bytes(&vs_blob), None, Some(&mut vs))?;
            device.CreatePixelShader(blob_bytes(&ps_blob), None, Some(&mut ps))?;
        }

        let sampler_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxLOD: f32::MAX,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            ..Default::default()
        };
        let mut sampler = None;
        unsafe { device.CreateSamplerState(&sampler_desc, Some(&mut sampler))? };

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<Params>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cbuffer = None;
        unsafe { device.CreateBuffer(&cb_desc, None, Some(&mut cbuffer))? };

        let classify = if unsafe { device.GetFeatureLevel() }.0 >= D3D_FEATURE_LEVEL_11_0.0 {
            (|| -> Result<(ID3D11ComputeShader, ID3D11Buffer)> {
                let blob = compile(CLASSIFY, s!("classify"), s!("cs_5_0"))?;
                let mut cs = None;
                unsafe { device.CreateComputeShader(blob_bytes(&blob), None, Some(&mut cs))? };
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<ClassifyParams>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                };
                let mut cb = None;
                unsafe { device.CreateBuffer(&desc, None, Some(&mut cb))? };
                Ok((cs.unwrap(), cb.unwrap()))
            })()
            .inspect_err(|e| crate::log(&format!("picture detection unavailable: {e}")))
            .ok()
        } else {
            None
        };

        Ok(Self {
            device,
            context,
            winrt_device,
            dxgi_factory,
            dcomp,
            vs: vs.unwrap(),
            ps: ps.unwrap(),
            sampler: sampler.unwrap(),
            cbuffer: cbuffer.unwrap(),
            classify,
            render_lock: std::sync::Mutex::new(()),
        })
    }

    /// A premultiplied-alpha swap chain for a DirectComposition visual.
    pub fn create_swap_chain(&self, width: u32, height: u32) -> Result<IDXGISwapChain1> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
            ..Default::default()
        };
        unsafe {
            self.dxgi_factory
                .CreateSwapChainForComposition(&self.device, &desc, None)
        }
    }

    /// Finds picture rectangles in the top-left `width`×`height` pixels of `source`.
    /// Returns them normalised to that area (empty if detection isn't available).
    pub fn find_pictures(
        &self,
        a: &mut Analyzer,
        source: &ID3D11Texture2D,
        width: u32,
        height: u32,
    ) -> Result<Vec<[f32; 4]>> {
        let Some((cs, cparams)) = &self.classify else {
            return Ok(Vec::new());
        };
        let (cw, ch) = (width / CELL as u32, height / CELL as u32);
        if cw < 16 || ch < 16 {
            return Ok(Vec::new());
        }
        let n = (cw * ch) as usize;
        let bytes = (n * 12) as u32;

        if a.cells != (cw, ch) || a.buffer.is_none() {
            a.buffer = None;
            a.uav = None;
            a.staging = None;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: bytes,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32,
                ..Default::default()
            };
            let staging_desc = D3D11_BUFFER_DESC {
                ByteWidth: bytes,
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            let uav_desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
                Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D11_BUFFER_UAV {
                        FirstElement: 0,
                        NumElements: (n * 3) as u32,
                        Flags: D3D11_BUFFER_UAV_FLAG_RAW.0 as u32,
                    },
                },
            };
            unsafe {
                self.device.CreateBuffer(&desc, None, Some(&mut a.buffer))?;
                self.device.CreateBuffer(&staging_desc, None, Some(&mut a.staging))?;
                self.device
                    .CreateUnorderedAccessView(a.buffer.as_ref().unwrap(), Some(&uav_desc), Some(&mut a.uav))?;
            }
            a.cells = (cw, ch);
        }

        {
            let _guard = self.render_lock.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                let mut srv = None;
                self.device.CreateShaderResourceView(source, None, Some(&mut srv))?;
                let params = ClassifyParams {
                    cells: [cw, ch],
                    size: [width, height],
                    ev_offset: (n * 4) as u32,
                    eh_offset: (n * 8) as u32,
                    pad: [0; 2],
                };
                let ctx = &self.context;
                ctx.UpdateSubresource(cparams, 0, None, &params as *const _ as *const _, 0, 0);
                ctx.CSSetShader(cs, None);
                ctx.CSSetConstantBuffers(0, Some(&[Some(cparams.clone())]));
                ctx.CSSetShaderResources(0, Some(&[srv]));
                ctx.CSSetUnorderedAccessViews(0, 1, Some(&a.uav), None);
                ctx.Dispatch(cw.div_ceil(8), ch.div_ceil(8), 1);
                ctx.CSSetShaderResources(0, Some(&[None]));
                ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
                ctx.CSSetShader(None, None);

                let staging = a.staging.as_ref().unwrap();
                ctx.CopyResource(staging, a.buffer.as_ref().unwrap());
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let data = std::slice::from_raw_parts(mapped.pData as *const u8, n * 12);
                a.cls.clear();
                a.cls.extend((0..n).map(|i| data[i * 4]));
                a.ev.clear();
                a.ev.extend_from_slice(&data[n * 4..n * 8]);
                a.eh.clear();
                a.eh.extend_from_slice(&data[n * 8..n * 12]);
                ctx.Unmap(staging, 0);
            }
        }

        let grid = Grid {
            w: cw as usize,
            h: ch as usize,
            cls: &a.cls,
            ev: &a.ev,
            eh: &a.eh,
            pix_w: width as usize,
            pix_h: height as usize,
        };
        Ok(a.finder.update(&grid))
    }

    /// Draws `source` hue-inverted into the swap chain's back buffer and presents it.
    /// `crop` = (u0, v0, du, dv) in normalized texture coordinates; pixels inside `keep`
    /// (content-relative 0..1 rectangles) stay as they are.
    pub fn render(
        &self,
        source: &ID3D11Texture2D,
        crop: [f32; 4],
        keep: &[[f32; 4]],
        swap_chain: &IDXGISwapChain1,
    ) -> Result<()> {
        let guard = self.render_lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let back: ID3D11Texture2D = swap_chain.GetBuffer(0)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            back.GetDesc(&mut desc);

            let mut rtv = None;
            self.device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
            let mut srv = None;
            self.device.CreateShaderResourceView(source, None, Some(&mut srv))?;

            let mut rects = [[0.0f32; 4]; MAX_RECTS];
            let count = keep.len().min(MAX_RECTS);
            rects[..count].copy_from_slice(&keep[..count]);
            let params = Params {
                crop,
                opts: [1.0, count as f32, 0.0, 0.0],
                rects,
            };
            let ctx = &self.context;
            ctx.UpdateSubresource(&self.cbuffer, 0, None, &params as *const _ as *const _, 0, 0);
            ctx.ClearRenderTargetView(rtv.as_ref().unwrap(), &[0.0, 0.0, 0.0, 0.0]);
            ctx.OMSetRenderTargets(Some(&[rtv.clone()]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: desc.Width as f32,
                Height: desc.Height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.cbuffer.clone())]));
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cbuffer.clone())]));
            ctx.PSSetShaderResources(0, Some(&[srv]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.Draw(4, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
            drop(guard); // Present waits for vsync; don't hold other windows up meanwhile

            swap_chain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs on the Windows CI runner: the HLSL must compile for both stages.
    #[test]
    fn shader_compiles() {
        compile(SHADER, s!("vmain"), s!("vs_4_0")).expect("vertex shader");
        compile(SHADER, s!("pmain"), s!("ps_4_0")).expect("pixel shader");
        compile(CLASSIFY, s!("classify"), s!("cs_5_0")).expect("picture classifier");
    }

    /// The CPU mirror of the shader maths: lightness flips, hue survives.
    #[test]
    fn hue_preserving_invert() {
        let inv = |c: [f32; 3]| {
            let mx = c[0].max(c[1]).max(c[2]);
            let mn = c[0].min(c[1]).min(c[2]);
            c.map(|v| (v + (1.0 - mx - mn)).clamp(0.0, 1.0))
        };
        assert_eq!(inv([1.0, 1.0, 1.0]), [0.0, 0.0, 0.0]); // white → black
        assert_eq!(inv([0.0, 0.0, 0.0]), [1.0, 1.0, 1.0]); // black → white
        let red = inv([0.9, 0.3, 0.3]); // a light red stays red, just darker
        assert!(red[0] > red[1] && red[1] == red[2] && red[0] < 0.9);
    }
}
