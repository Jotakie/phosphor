//! GPU renderer (Direct3D 11). The CPU only uploads the small cell grid
//! (glyph index + color per character, ~90 KB per frame); one pixel shader
//! draws every pixel: backdrop, bloom, glyphs, wave and scanlines.
//! Used by the engine; falls back to the CPU compositor if unavailable.

use std::ffi::c_void;
use std::mem::zeroed;

use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use crate::player::Player;

const SHADER: &str = r#"
cbuffer P : register(b0) {
    float2 pitch; float2 offset;
    float2 grid;  float2 glyph;
    float4 bg;
    float atlasCols; float glow; float scan; float backdrop;
    float waveAmp; float wavePhase; float2 pad;
};
Texture2D<uint>   G : register(t0);   // glyph index per cell
Texture2D<float4> C : register(t1);   // text color per cell
Texture2D<float4> B : register(t2);   // backdrop color per cell
Texture2D<float>  A : register(t3);   // glyph atlas
Texture2D<float4> L : register(t4);   // bloom light per cell
SamplerState S : register(s0);

float4 vs_main(uint id : SV_VertexID) : SV_Position {
    float2 t = float2((id << 1) & 2, id & 2);
    return float4(t * float2(2, -2) + float2(-1, 1), 0, 1);
}

float4 ps_main(float4 pos : SV_Position) : SV_Target {
    float2 p = floor(pos.xy);
    float row = floor((p.y - offset.y) / pitch.y);
    float shift = trunc(waveAmp * sin(row * 0.35 + wavePhase));
    float2 q = float2(p.x - offset.x - shift, p.y - offset.y);
    float2 cell = floor(q / pitch);
    bool inside = cell.x >= 0 && cell.y >= 0 && cell.x < grid.x && cell.y < grid.y;
    int3 ci = int3(int2(cell), 0);

    float3 col = bg.rgb;
    if (inside && backdrop > 0) col = B.Load(ci).rgb;
    if (glow > 0) {
        // Bloom: 3x3 bilinear taps over the per-cell light (blur happens here, not on the CPU).
        float2 uv = ((p + 0.5 - offset) / pitch) / grid;
        float2 d = 1.5 / grid;
        float3 acc = 0;
        [unroll] for (int j = -1; j <= 1; j++)
        [unroll] for (int i = -1; i <= 1; i++) {
            float w = (i == 0 ? 2.0 : 1.0) * (j == 0 ? 2.0 : 1.0);
            acc += w * L.SampleLevel(S, uv + float2(i, j) * d, 0).rgb;
        }
        col += acc * (4.0 / 16.0);
    }
    if (inside) {
        uint g = G.Load(ci);
        float2 local = q - cell * pitch;
        if (g != 0 && local.x < glyph.x && local.y < glyph.y) {
            uint ac = (uint)atlasCols;
            float2 at = float2((g % ac) * glyph.x, (g / ac) * glyph.y) + local;
            float cov = A.Load(int3(int2(at), 0));
            col = lerp(col, C.Load(ci).rgb, cov);
        }
    }
    if (scan > 0 && fmod(p.y, 3) == 2) col *= 1 - scan * 0.82;
    return float4(saturate(col), 1);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Constants {
    pitch: [f32; 2],
    offset: [f32; 2],
    grid: [f32; 2],
    glyph: [f32; 2],
    bg: [f32; 4],
    atlas_cols: f32,
    glow: f32,
    scan: f32,
    backdrop: f32,
    wave_amp: f32,
    wave_phase: f32,
    pad: [f32; 2],
}

struct Tex {
    tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
}

pub struct GpuRenderer {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    swap: IDXGISwapChain1,
    rtv: ID3D11RenderTargetView,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cbuf: ID3D11Buffer,
    w: u32,
    h: u32,
    /// (player generation, cols, rows) the textures below were made for.
    made_for: Option<(u64, usize, usize)>,
    atlas: Option<Tex>,
    atlas_cols: usize,
    glyphs: Option<Tex>,
    colors: Option<Tex>,
    backs: Option<Tex>,
    light: Option<Tex>,
    packed: Vec<u32>,
    pub flip_model: bool,
}

fn err(ctx: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("{ctx}: {}", e.message())
}

fn compile(entry: &str, target: &str) -> Result<ID3DBlob, String> {
    let entry = std::ffi::CString::new(entry).unwrap();
    let target = std::ffi::CString::new(target).unwrap();
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let r = unsafe {
        D3DCompile(
            SHADER.as_ptr() as *const c_void,
            SHADER.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry.as_ptr() as *const u8),
            PCSTR(target.as_ptr() as *const u8),
            1 << 15, // D3DCOMPILE_OPTIMIZATION_LEVEL3
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = r {
        let msg = errors
            .map(|b| unsafe {
                let s = std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize());
                String::from_utf8_lossy(s).to_string()
            })
            .unwrap_or_else(|| e.message());
        return Err(format!("shader: {msg}"));
    }
    code.ok_or_else(|| "shader: no code".into())
}

fn blob_bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

impl GpuRenderer {
    pub fn new(hwnd: *mut c_void, w: usize, h: usize) -> Result<GpuRenderer, String> {
        unsafe {
            let mut device: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
            .map_err(err("D3D11 device"))?;
            let device = device.ok_or("no device")?;
            let ctx = ctx.ok_or("no device context")?;

            let factory: IDXGIFactory2 = device
                .cast::<IDXGIDevice>()
                .and_then(|d| d.GetAdapter())
                .and_then(|a| a.GetParent())
                .map_err(err("DXGI factory"))?;

            // Flip model is cheapest; fall back to the classic model for odd setups.
            let mut desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w as u32,
                Height: h as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
                ..zeroed()
            };
            let mut flip_model = true;
            let swap = match factory.CreateSwapChainForHwnd(&device, HWND(hwnd), &desc, None, None::<&IDXGIOutput>) {
                Ok(s) => s,
                Err(_) => {
                    flip_model = false;
                    desc.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
                    desc.BufferCount = 1;
                    factory
                        .CreateSwapChainForHwnd(&device, HWND(hwnd), &desc, None, None::<&IDXGIOutput>)
                        .map_err(err("swap chain"))?
                }
            };

            let back: ID3D11Texture2D = swap.GetBuffer(0).map_err(err("back buffer"))?;
            let mut rtv = None;
            device
                .CreateRenderTargetView(&back, None, Some(&mut rtv))
                .map_err(err("render target"))?;

            let vs_code = compile("vs_main", "vs_4_0")?;
            let ps_code = compile("ps_main", "ps_4_0")?;
            let mut vs = None;
            device
                .CreateVertexShader(blob_bytes(&vs_code), None, Some(&mut vs))
                .map_err(err("vertex shader"))?;
            let mut ps = None;
            device
                .CreatePixelShader(blob_bytes(&ps_code), None, Some(&mut ps))
                .map_err(err("pixel shader"))?;

            let sdesc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                BorderColor: [0.0; 4],
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
            };
            let mut sampler = None;
            device
                .CreateSamplerState(&sdesc, Some(&mut sampler))
                .map_err(err("sampler"))?;

            let bdesc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<Constants>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cbuf = None;
            device
                .CreateBuffer(&bdesc, None, Some(&mut cbuf))
                .map_err(err("constant buffer"))?;

            Ok(GpuRenderer {
                device,
                ctx,
                swap,
                rtv: rtv.ok_or("no render target")?,
                vs: vs.ok_or("no vertex shader")?,
                ps: ps.ok_or("no pixel shader")?,
                sampler: sampler.ok_or("no sampler")?,
                cbuf: cbuf.ok_or("no constant buffer")?,
                w: w as u32,
                h: h as u32,
                made_for: None,
                atlas: None,
                atlas_cols: 1,
                glyphs: None,
                colors: None,
                backs: None,
                light: None,
                packed: Vec::new(),
                flip_model,
            })
        }
    }

    fn make_tex(&self, w: usize, h: usize, format: DXGI_FORMAT, init: Option<(&[u8], usize)>) -> Result<Tex, String> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w.max(1) as u32,
                Height: h.max(1) as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: if init.is_some() {
                    D3D11_USAGE_IMMUTABLE
                } else {
                    D3D11_USAGE_DYNAMIC
                },
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: if init.is_some() {
                    0
                } else {
                    D3D11_CPU_ACCESS_WRITE.0 as u32
                },
                MiscFlags: 0,
            };
            let mut tex = None;
            match init {
                Some((data, pitch)) => {
                    let mut sd: D3D11_SUBRESOURCE_DATA = zeroed();
                    sd.pSysMem = data.as_ptr() as *const c_void;
                    sd.SysMemPitch = pitch as u32;
                    self.device.CreateTexture2D(&desc, Some(&sd), Some(&mut tex))
                }
                None => self.device.CreateTexture2D(&desc, None, Some(&mut tex)),
            }
            .map_err(err("texture"))?;
            let tex = tex.ok_or("no texture")?;
            let mut srv = None;
            self.device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))
                .map_err(err("texture view"))?;
            Ok(Tex {
                tex,
                srv: srv.ok_or("no texture view")?,
            })
        }
    }

    /// Copy `rows` rows of `row_bytes` each into a dynamic texture.
    fn upload(&self, t: &Tex, data: &[u8], row_bytes: usize, rows: usize) -> Result<(), String> {
        unsafe {
            let mut m: D3D11_MAPPED_SUBRESOURCE = zeroed();
            self.ctx
                .Map(&t.tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))
                .map_err(err("map"))?;
            let dst = m.pData as *mut u8;
            for r in 0..rows {
                std::ptr::copy_nonoverlapping(
                    data.as_ptr().add(r * row_bytes),
                    dst.add(r * m.RowPitch as usize),
                    row_bytes,
                );
            }
            self.ctx.Unmap(&t.tex, 0);
        }
        Ok(())
    }

    fn rebuild(&mut self, player: &mut Player) -> Result<(), String> {
        let (canvas, _, _, _) = player.gpu_inputs();
        let lay = canvas.layout;
        let (gw, gh) = canvas.glyph_size();
        let (count, masks) = canvas.glyph_masks();
        // Glyph atlas: up to 64 glyphs per row.
        let ac = count.clamp(1, 64);
        let arows = count.div_ceil(ac).max(1);
        let (aw, ah) = (ac * gw, arows * gh);
        let mut atlas = vec![0u8; aw * ah];
        for g in 0..count {
            let (ox, oy) = ((g % ac) * gw, (g / ac) * gh);
            for y in 0..gh {
                let src = &masks[(g * gh + y) * gw..(g * gh + y + 1) * gw];
                atlas[(oy + y) * aw + ox..(oy + y) * aw + ox + gw].copy_from_slice(src);
            }
        }
        self.atlas = Some(self.make_tex(aw, ah, DXGI_FORMAT_R8_UNORM, Some((&atlas, aw)))?);
        self.atlas_cols = ac;
        let (cols, rows) = (lay.cols, lay.rows);
        self.glyphs = Some(self.make_tex(cols, rows, DXGI_FORMAT_R16_UINT, None)?);
        self.colors = Some(self.make_tex(cols, rows, DXGI_FORMAT_B8G8R8A8_UNORM, None)?);
        self.backs = Some(self.make_tex(cols, rows, DXGI_FORMAT_B8G8R8A8_UNORM, None)?);
        self.light = Some(self.make_tex(cols, rows, DXGI_FORMAT_B8G8R8A8_UNORM, None)?);
        self.made_for = Some((player.generation, cols, rows));
        Ok(())
    }

    /// Upload the current frame's cells and draw it.
    pub fn render(&mut self, player: &mut Player) -> Result<(), String> {
        let gen = player.generation;
        let (cols, rows) = {
            let (canvas, _, _, _) = player.gpu_inputs();
            (canvas.layout.cols, canvas.layout.rows)
        };
        if self.made_for != Some((gen, cols, rows)) {
            self.rebuild(player)?;
        }

        let (canvas, cells, p, t) = player.gpu_inputs();
        let lay = canvas.layout;
        let (gw, gh) = canvas.glyph_size();
        let as_bytes16 = |v: &[u16]| unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
        let as_bytes32 = |v: &[u32]| unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 4) };

        self.upload(self.glyphs.as_ref().unwrap(), as_bytes16(&cells.glyph), cols * 2, rows)?;
        self.upload(self.colors.as_ref().unwrap(), as_bytes32(&cells.color), cols * 4, rows)?;
        if p.backdrop > 0.0 {
            self.upload(self.backs.as_ref().unwrap(), as_bytes32(&cells.back), cols * 4, rows)?;
        }
        if p.glow > 0.0 {
            // Unblurred light per cell, stored at 1/4 scale (the shader multiplies by 4).
            let cov = canvas.coverage();
            let gain = (p.glow * 2.2 / 4.0 * 256.0) as u32;
            self.packed.clear();
            self.packed.extend(cells.glyph.iter().zip(&cells.color).map(|(&g, &c)| {
                if g == 0 {
                    return 0;
                }
                let k = cov[g as usize] * gain >> 8; // 0..~560
                let ch = |s: u32| (((c >> s) & 0xff) * k >> 8).min(255) << s;
                ch(16) | ch(8) | ch(0)
            }));
            let packed = std::mem::take(&mut self.packed);
            self.upload(self.light.as_ref().unwrap(), as_bytes32(&packed), cols * 4, rows)?;
            self.packed = packed;
        }

        let bg = p.background;
        let consts = Constants {
            pitch: [lay.pitch_x as f32, lay.pitch_y as f32],
            offset: [lay.off_x as f32, lay.off_y as f32],
            grid: [cols as f32, rows as f32],
            glyph: [gw as f32, gh as f32],
            bg: [bg.0 as f32 / 255.0, bg.1 as f32 / 255.0, bg.2 as f32 / 255.0, 1.0],
            atlas_cols: self.atlas_cols as f32,
            glow: p.glow,
            scan: p.scanlines,
            backdrop: p.backdrop,
            wave_amp: if p.wave > 0.0 { p.wave * lay.pitch_x as f32 } else { 0.0 },
            wave_phase: t * p.wave_speed * 2.0,
            pad: [0.0; 2],
        };
        unsafe {
            let mut m: D3D11_MAPPED_SUBRESOURCE = zeroed();
            self.ctx
                .Map(&self.cbuf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))
                .map_err(err("map constants"))?;
            std::ptr::write(m.pData as *mut Constants, consts);
            self.ctx.Unmap(&self.cbuf, 0);
        }
        self.redraw()
    }

    /// Draw again with the last uploaded data (e.g. after WM_PAINT).
    pub fn redraw(&mut self) -> Result<(), String> {
        let (Some(g), Some(c), Some(b), Some(a), Some(l)) =
            (&self.glyphs, &self.colors, &self.backs, &self.atlas, &self.light)
        else {
            return Ok(());
        };
        unsafe {
            let ctx = &self.ctx;
            ctx.OMSetRenderTargets(Some(&[Some(self.rtv.clone())]), None::<&ID3D11DepthStencilView>);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.w as f32,
                Height: self.h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetShaderResources(
                0,
                Some(&[
                    Some(g.srv.clone()),
                    Some(c.srv.clone()),
                    Some(b.srv.clone()),
                    Some(a.srv.clone()),
                    Some(l.srv.clone()),
                ]),
            );
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cbuf.clone())]));
            ctx.Draw(3, 0);
            let hr = self.swap.Present(0, DXGI_PRESENT(0));
            if hr.is_err() {
                return Err(format!("present failed: {}", windows::core::Error::from(hr).message()));
            }
            if self.flip_model {
                // Flip model unbinds the back buffer after Present; bind it again next time.
                ctx.OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
            }
        }
        Ok(())
    }
}
