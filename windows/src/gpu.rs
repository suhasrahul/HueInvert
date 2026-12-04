//! Direct3D 11 device + the hue-preserving invert shader (port of InvertRenderer.swift).
//!
//! Hue-preserving inversion flips HSL lightness while keeping hue and saturation:
//!   rgb' = rgb + (1 - max(rgb) - min(rgb))
//! White <-> black, greys mirror, and a red stays red (unlike a plain 1 - rgb invert).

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

const SHADER: &str = r#"
Texture2D    tex : register(t0);
SamplerState smp : register(s0);
cbuffer Params : register(b0) { float4 crop; float4 opts; };   // crop = (u0, v0, du, dv); opts.x = strength

struct VOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

VOut vmain(uint id : SV_VertexID) {
    // triangle strip: 0 = top-left, 1 = top-right, 2 = bottom-left, 3 = bottom-right
    float2 t = float2(id & 1, (id >> 1) & 1);
    VOut o;
    o.pos = float4(t.x * 2.0 - 1.0, 1.0 - t.y * 2.0, 0.0, 1.0);
    o.uv  = crop.xy + t * crop.zw;
    return o;
}

float4 pmain(VOut i) : SV_Target {
    float4 c = tex.Sample(smp, i.uv);
    if (c.a <= 0.0) return float4(0, 0, 0, 0);
    float3 rgb = c.rgb / c.a;                                 // un-premultiply
    float mx = max(rgb.r, max(rgb.g, rgb.b));
    float mn = min(rgb.r, min(rgb.g, rgb.b));
    float3 inv = saturate(rgb + (1.0 - mx - mn));
    rgb = lerp(rgb, inv, opts.x);
    return float4(rgb * c.a, c.a);                            // re-premultiply
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    crop: [f32; 4],
    opts: [f32; 4],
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
    /// The immediate context is shared; a whole draw sequence must not interleave.
    render_lock: std::sync::Mutex<()>,
}

// D3D11 objects are free-threaded once the device is multithread-protected; DComp is only
// touched from the UI thread.
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code = None;
    let mut errors = None;
    let hr = unsafe {
        D3DCompile(
            SHADER.as_ptr() as *const _,
            SHADER.len(),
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

        let vs_blob = compile(s!("vmain"), s!("vs_4_0"))?;
        let ps_blob = compile(s!("pmain"), s!("ps_4_0"))?;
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

    /// Draws `source` hue-inverted into the swap chain's back buffer and presents it.
    /// `crop` = (u0, v0, du, dv) in normalized texture coordinates.
    pub fn render(&self, source: &ID3D11Texture2D, crop: [f32; 4], swap_chain: &IDXGISwapChain1) -> Result<()> {
        let guard = self.render_lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let back: ID3D11Texture2D = swap_chain.GetBuffer(0)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            back.GetDesc(&mut desc);

            let mut rtv = None;
            self.device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
            let mut srv = None;
            self.device.CreateShaderResourceView(source, None, Some(&mut srv))?;

            let params = Params {
                crop,
                opts: [1.0, 0.0, 0.0, 0.0],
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
        compile(s!("vmain"), s!("vs_4_0")).expect("vertex shader");
        compile(s!("pmain"), s!("ps_4_0")).expect("pixel shader");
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
