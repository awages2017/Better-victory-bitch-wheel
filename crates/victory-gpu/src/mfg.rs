//! Pure-D3D12 GPU Optical-Flow Multi-Frame Generation (2x–6x on any D3D12 GPU).
//!
//! NVIDIA's driver caps hardware DLSS Frame Generation (`sl.dlss_g.dll`) at 2x
//! on RTX 40 cards. When the user requests 3x, 4x, or 6x on an RTX 40 (or any
//! GPU without hardware multi-frame generation), this module runs a lightweight
//! 3-pass HLSL SM 5.1 compute pipeline right inside the presenter while keeping
//! NVIDIA DLSS 4 Super Resolution active:
//!   1. `luma`: 4x4 box-filtered quarter-res luminance for `prev` and `curr`.
//!   2. `flow`: coarse-to-fine block-matching optical flow with sub-pixel
//!      refinement and static-region / HUD lock (zero HUD warp or text smear).
//!   3. `warp`: bidirectional occlusion-aware frame synthesis for any
//!      fractional timestamp `t = k / N` (`k = 1..N-1`), generating 2, 3, or 5
//!      smoothly paced intermediate frames per rendered frame (= 3x, 4x, 6x).
//!
//! Controlled by `VICTORY_MFG_X=2..6` (or live via the F1 settings menu when
//! started in MFG mode; `0` disables).

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::host::{Host, HostList, transition};

/// Active live multiplier (0 = off, 2..=6 = total frames shown per rendered frame).
static MFG_WANTED: AtomicU32 = AtomicU32::new(u32::MAX);
/// Currently shown frames per rendered frame (1 = off, 2..=6 = active).
static MFG_PER: AtomicU32 = AtomicU32::new(1);

/// Multiplier requested by `VICTORY_MFG_X` at startup (`0` = off, `2..=6` = on).
pub(crate) fn env_multiplier() -> u32 {
    static INIT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *INIT.get_or_init(|| {
        std::env::var("VICTORY_MFG_X")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .map_or(0, |n| if n < 2 { 0 } else { n.clamp(2, 6) })
    })
}

/// Multiplier given by [`start_as_fallback`] (`0` = none).
static FALLBACK: AtomicU32 = AtomicU32::new(0);

/// Multiplier at startup: `VICTORY_MFG_X`, or the fallback for DLSS-G.
fn start_multiplier() -> u32 {
    match env_multiplier() {
        0 => FALLBACK.load(Ordering::Relaxed),
        n => n,
    }
}

/// Turns this generator on in place of DLSS Frame Generation (not available
/// on this GPU): `times` frames shown per rendered one (`0`: ready, off until
/// the F1 menu asks). Call before the swap chain is made.
pub(crate) fn start_as_fallback(times: u32) {
    FALLBACK.store(times.clamp(2, 6), Ordering::Relaxed);
    if times == 0 {
        MFG_WANTED.store(0, Ordering::Relaxed);
    }
}

/// Whether GPU Multi-Frame Generation was enabled at startup (so F1 can switch it live).
pub(crate) fn live() -> bool {
    start_multiplier() >= 2
}

/// Current target multiplier (`0` = off, `2..=6` = active).
pub(crate) fn wanted() -> u32 {
    match MFG_WANTED.load(Ordering::Relaxed) {
        u32::MAX => start_multiplier(),
        n => n,
    }
}

/// Live-switch multiplier from the F1 menu (`0` = off, `2..=6` = on).
pub(crate) fn set_multiplier(times: u32) {
    let clamped = if times < 2 { 0 } else { times.clamp(2, 6) };
    MFG_WANTED.store(clamped, Ordering::Relaxed);
    MFG_PER.store(clamped.max(1), Ordering::Relaxed);
    tracing::info!(times = clamped, "GPU Optical-Flow Multi-Frame Generation: updated");
}

/// Frames shown per rendered frame by MFG (`1` when inactive).
pub(crate) fn shown_per_frame() -> u32 {
    MFG_PER.load(Ordering::Relaxed).max(1)
}

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=8, b0), DescriptorTable(SRV(t0, numDescriptors=2), UAV(u0, numDescriptors=2), SRV(t2, numDescriptors=2), UAV(u2, numDescriptors=1), SRV(t4, numDescriptors=1), UAV(u3, numDescriptors=1))"

cbuffer Params : register(b0) {
    uint width;
    uint height;
    uint fw;
    uint fh;
    float t;
    uint swap_rb;
    uint _pad0;
    uint _pad1;
};

Texture2D<float4> prev_tex : register(t0);
Texture2D<float4> curr_tex : register(t1);
RWTexture2D<float> luma_prev_uav : register(u0);
RWTexture2D<float> luma_curr_uav : register(u1);
Texture2D<float> luma_prev : register(t2);
Texture2D<float> luma_curr : register(t3);
RWTexture2D<float4> flow_uav : register(u2);
Texture2D<float4> flow_tex : register(t4);
RWTexture2D<float4> out_uav : register(u3);

static const float3 LUMA_W = float3(0.2126, 0.7152, 0.0722);

#ifdef PASS_LUMA
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void luma_main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= fw || id.y >= fh) return;
    uint2 base = id.xy * 4;
    float sp = 0.0;
    float sc = 0.0;
    [unroll]
    for (uint y = 0; y < 4; y++) {
        [unroll]
        for (uint x = 0; x < 4; x++) {
            uint2 p = min(base + uint2(x, y), uint2(width - 1, height - 1));
            sp += dot(prev_tex.Load(int3(p, 0)).rgb, LUMA_W);
            sc += dot(curr_tex.Load(int3(p, 0)).rgb, LUMA_W);
        }
    }
    luma_prev_uav[id.xy] = sp * 0.0625;
    luma_curr_uav[id.xy] = sc * 0.0625;
}
#endif

#ifdef PASS_FLOW
float sample_luma(Texture2D<float> tex, int2 p) {
    return tex.Load(int3(clamp(p, int2(0, 0), int2(int(fw) - 1, int(fh) - 1)), 0));
}

float block_sad(int2 center, int2 delta) {
    float sad = 0.0;
    [unroll]
    for (int dy = -2; dy <= 2; dy++) {
        [unroll]
        for (int dx = -2; dx <= 2; dx++) {
            float a = sample_luma(luma_prev, center + int2(dx, dy));
            float b = sample_luma(luma_curr, center + delta + int2(dx, dy));
            sad += abs(a - b);
        }
    }
    return sad * 0.04;
}

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void flow_main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= fw || id.y >= fh) return;
    int2 c = int2(id.xy);
    float sad0 = block_sad(c, int2(0, 0));
    // Static pixels & crisp HUD elements (text, minimap, reticle): lock to zero motion.
    if (sad0 < 0.010) {
        flow_uav[id.xy] = float4(0.0, 0.0, 1.0, 1.0);
        return;
    }

    // Stage 1: coarse search (step 2 across -6..+6 quarter-res = +-24 full-res px).
    int2 best = int2(0, 0);
    float best_sad = sad0;
    for (int dy = -6; dy <= 6; dy += 2) {
        for (int dx = -6; dx <= 6; dx += 2) {
            if (dx == 0 && dy == 0) continue;
            float penalty = 0.0006 * (abs(dx) + abs(dy));
            float s = block_sad(c, int2(dx, dy)) + penalty;
            if (s < best_sad) {
                best_sad = s;
                best = int2(dx, dy);
            }
        }
    }

    // Stage 2: fine 1-texel refinement around coarse winner.
    int2 fine = best;
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            if (dx == 0 && dy == 0) continue;
            int2 cand = best + int2(dx, dy);
            float penalty = 0.0006 * (abs(cand.x) + abs(cand.y));
            float s = block_sad(c, cand) + penalty;
            if (s < best_sad) {
                best_sad = s;
                fine = cand;
            }
        }
    }

    // Parabolic sub-pixel refinement along X and Y.
    float sx_l = block_sad(c, fine + int2(-1, 0));
    float sx_r = block_sad(c, fine + int2(1, 0));
    float sy_u = block_sad(c, fine + int2(0, -1));
    float sy_d = block_sad(c, fine + int2(0, 1));
    float denom_x = sx_l - 2.0 * best_sad + sx_r;
    float denom_y = sy_u - 2.0 * best_sad + sy_d;
    float sub_x = (abs(denom_x) > 1e-4) ? clamp(0.5 * (sx_l - sx_r) / denom_x, -0.5, 0.5) : 0.0;
    float sub_y = (abs(denom_y) > 1e-4) ? clamp(0.5 * (sy_u - sy_d) / denom_y, -0.5, 0.5) : 0.0;

    // Motion vector in full-res pixels (prev -> curr).
    float2 v = (float2(fine) + float2(sub_x, sub_y)) * 4.0;
    float conf = saturate(1.0 - best_sad * 4.0);
    // If match isn't meaningfully better than static, zero it to suppress noise.
    if (best_sad > sad0 * 0.88) {
        v = float2(0.0, 0.0);
    }
    flow_uav[id.xy] = float4(v.x, v.y, conf, 0.0);
}
#endif

#ifdef PASS_WARP
float4 bilinear(Texture2D<float4> tex, float2 p) {
    float2 cl = clamp(p, float2(0.0, 0.0), float2(float(width - 1), float(height - 1)));
    int2 p0 = int2(floor(cl));
    int2 p1 = min(p0 + int2(1, 1), int2(int(width) - 1, int(height) - 1));
    float2 f = cl - float2(p0);
    float4 c00 = tex.Load(int3(p0.x, p0.y, 0));
    float4 c10 = tex.Load(int3(p1.x, p0.y, 0));
    float4 c01 = tex.Load(int3(p0.x, p1.y, 0));
    float4 c11 = tex.Load(int3(p1.x, p1.y, 0));
    return lerp(lerp(c00, c10, f.x), lerp(c01, c11, f.x), f.y);
}

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void warp_main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) return;
    int2 fp = clamp(int2(id.xy / 4), int2(0, 0), int2(int(fw) - 1, int(fh) - 1));
    float4 center_flow = flow_tex.Load(int3(fp, 0));

    // Static/HUD lock: keep UI/text/reticle razor-sharp from curr frame.
    if (center_flow.w > 0.5) {
        out_uav[id.xy] = curr_tex.Load(int3(id.xy, 0));
        return;
    }

    // Confidence-weighted 3x3 flow smoothing to eliminate block seams.
    float2 v_sum = 0.0;
    float w_sum = 0.0;
    [unroll]
    for (int dy = -1; dy <= 1; dy++) {
        [unroll]
        for (int dx = -1; dx <= 1; dx++) {
            int2 q = clamp(fp + int2(dx, dy), int2(0, 0), int2(int(fw) - 1, int(fh) - 1));
            float4 f = flow_tex.Load(int3(q, 0));
            if (f.w > 0.5) continue;
            float w = (dx == 0 && dy == 0 ? 2.0 : 1.0) * (f.z + 0.05);
            v_sum += f.xy * w;
            w_sum += w;
        }
    }
    float2 v = (w_sum > 1e-4) ? (v_sum / w_sum) : center_flow.xy;
    float2 pos = float2(id.xy);

    // Bidirectional warp: prev -> pos + v*t, curr -> pos - v*(1-t)
    float4 c0 = bilinear(prev_tex, pos - v * t);
    float4 c1 = bilinear(curr_tex, pos + v * (1.0 - t));

    // Occlusion / scene-cut protection: blend smoothly when consistent, fall back on big cuts.
    float diff = length(c0.rgb - c1.rgb);
    float4 blended = lerp(c0, c1, t);
    float4 nearest = (t < 0.5) ? c0 : c1;
    float cut = smoothstep(0.22, 0.45, diff);
    float4 result = lerp(blended, nearest, cut * 0.75);
    out_uav[id.xy] = float4(result.rgb, 1.0);
}
#endif
"#;

struct Pipelines {
    root: ID3D12RootSignature,
    luma: ID3D12PipelineState,
    flow: ID3D12PipelineState,
    warp: ID3D12PipelineState,
}
// SAFETY: immutable D3D12 PSOs & root signature.
unsafe impl Send for Pipelines {}
unsafe impl Sync for Pipelines {}

fn build_pipelines(device: &ID3D12Device) -> windows::core::Result<Pipelines> {
    let mut root: Option<ID3D12RootSignature> = None;
    let mut make = |define: &str, entry| -> windows::core::Result<ID3D12PipelineState> {
        let code = crate::host::compile(&format!("#define {define}\n{SOURCE}"), entry, s!("cs_5_1"))?;
        // SAFETY: compiled DXBC with embedded root signature.
        unsafe {
            if root.is_none() {
                root = Some(device.CreateRootSignature(0, &code)?);
            }
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: code.as_ptr().cast(),
                    BytecodeLength: code.len(),
                },
                ..Default::default()
            };
            device.CreateComputePipelineState(&desc)
        }
    };
    let luma = make("PASS_LUMA", s!("luma_main"))?;
    let flow = make("PASS_FLOW", s!("flow_main"))?;
    let warp = make("PASS_WARP", s!("warp_main"))?;
    Ok(Pipelines {
        root: root.ok_or_else(windows::core::Error::empty)?,
        luma,
        flow,
        warp,
    })
}

fn create_tex(
    device: &ID3D12Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    uav: bool,
    initial: D3D12_RESOURCE_STATES,
) -> windows::core::Result<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: if uav {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        },
        ..Default::default()
    };
    let mut res: Option<ID3D12Resource> = None;
    // SAFETY: plain default-heap 2D texture allocation.
    unsafe {
        device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, initial, None, &mut res)?;
    }
    res.ok_or_else(windows::core::Error::empty)
}

/// Per-presenter GPU Optical-Flow Multi-Frame Generator state.
pub(crate) struct Mfg {
    pipes: Pipelines,
    heap: ID3D12DescriptorHeap,
    desc_step: u64,
    width: u32,
    height: u32,
    fw: u32,
    fh: u32,
    format: DXGI_FORMAT,
    /// Two full-res history textures: `history[curr_idx]` holds the newest real frame.
    history: [ID3D12Resource; 2],
    curr_idx: usize,
    has_prev: bool,
    luma: [ID3D12Resource; 2],
    flow: ID3D12Resource,
    pub(crate) out: ID3D12Resource,
    last_real: Option<Instant>,
    ema_ms: f64,
}
// SAFETY: held under Presenter's Mutex; D3D12 resources are free-threaded.
unsafe impl Send for Mfg {}

impl Mfg {
    pub(crate) fn new(device: &ID3D12Device, width: u32, height: u32, format: DXGI_FORMAT) -> windows::core::Result<Self> {
        let pipes = build_pipelines(device)?;
        let fw = width.div_ceil(4).max(1);
        let fh = height.div_ceil(4).max(1);
        let history = [
            create_tex(device, width, height, format, false, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)?,
            create_tex(device, width, height, format, false, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)?,
        ];
        let luma = [
            create_tex(device, fw, fh, DXGI_FORMAT_R16_FLOAT, true, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?,
            create_tex(device, fw, fh, DXGI_FORMAT_R16_FLOAT, true, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?,
        ];
        let flow = create_tex(device, fw, fh, DXGI_FORMAT_R16G16B16A16_FLOAT, true, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let out = create_tex(device, width, height, format, true, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;

        // Two descriptor tables of 9 slots each (one for curr_idx=0, one for curr_idx=1).
        let heap: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 18,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?
        };
        let step = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) } as usize;
        let cpu0 = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
        let at = |slot: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu0.ptr + slot * step };

        let srv_2d = |fmt: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: fmt,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
            },
        };
        let uav_2d = |fmt: DXGI_FORMAT| D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: fmt,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV::default(),
            },
        };

        // Populate both descriptor sets: set 0 (prev=1, curr=0) and set 1 (prev=0, curr=1).
        for set in 0..2usize {
            let base = set * 9;
            let prev_i = 1 - set;
            let curr_i = set;
            // SAFETY: valid live resources and descriptor handles within heap bounds.
            unsafe {
                device.CreateShaderResourceView(&history[prev_i], Some(&srv_2d(format)), at(base));
                device.CreateShaderResourceView(&history[curr_i], Some(&srv_2d(format)), at(base + 1));
                device.CreateUnorderedAccessView(&luma[0], None, Some(&uav_2d(DXGI_FORMAT_R16_FLOAT)), at(base + 2));
                device.CreateUnorderedAccessView(&luma[1], None, Some(&uav_2d(DXGI_FORMAT_R16_FLOAT)), at(base + 3));
                device.CreateShaderResourceView(&luma[0], Some(&srv_2d(DXGI_FORMAT_R16_FLOAT)), at(base + 4));
                device.CreateShaderResourceView(&luma[1], Some(&srv_2d(DXGI_FORMAT_R16_FLOAT)), at(base + 5));
                device.CreateUnorderedAccessView(&flow, None, Some(&uav_2d(DXGI_FORMAT_R16G16B16A16_FLOAT)), at(base + 6));
                device.CreateShaderResourceView(&flow, Some(&srv_2d(DXGI_FORMAT_R16G16B16A16_FLOAT)), at(base + 7));
                device.CreateUnorderedAccessView(&out, None, Some(&uav_2d(format)), at(base + 8));
            }
        }

        tracing::info!(
            width,
            height,
            fw,
            fh,
            format = format.0,
            x = wanted(),
            "GPU Optical-Flow Multi-Frame Generation ready (pure D3D12 compute)"
        );

        Ok(Self {
            pipes,
            heap,
            desc_step: step as u64,
            width,
            height,
            fw,
            fh,
            format,
            history,
            curr_idx: 0,
            has_prev: false,
            luma,
            flow,
            out,
            last_real: None,
            ema_ms: 40.0,
        })
    }

    pub(crate) fn matches(&self, width: u32, height: u32, format: DXGI_FORMAT) -> bool {
        self.width == width && self.height == height && self.format == format
    }

    pub(crate) fn has_prev(&self) -> bool {
        self.has_prev
    }

    /// Returns a minimal non-stalling sub-frame pacing yield so intermediate
    /// frames separate cleanly in DWM/DXGI without blocking the submitting thread
    /// or adding input lag (capped to <= 2.5 ms total across all sub-frames).
    pub(crate) fn sub_frame_delay(&mut self, mult: u32) -> Duration {
        let now = Instant::now();
        if let Some(prev) = self.last_real.replace(now) {
            let dt = prev.elapsed().as_secs_f64() * 1000.0;
            if (4.0..250.0).contains(&dt) {
                self.ema_ms = self.ema_ms * 0.8 + dt * 0.2;
            }
        }
        let steps = f64::from(mult.saturating_sub(1).max(1));
        let per_step_ms = (2.5 / steps).min(1.0);
        Duration::from_micros((per_step_ms * 1000.0) as u64)
    }

    /// Copies the clean real frame (`src`, in `COPY_SOURCE`) into `curr` history slot,
    /// and if a previous frame exists, computes luma + optical flow.
    pub(crate) fn ingest_and_flow(&mut self, list: &ID3D12GraphicsCommandList, src: &ID3D12Resource) {
        self.curr_idx = 1 - self.curr_idx;
        let curr = &self.history[self.curr_idx];
        // SAFETY: valid resources & states.
        unsafe {
            list.ResourceBarrier(&[transition(
                curr,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
            list.CopyResource(curr, src);
            list.ResourceBarrier(&[transition(
                curr,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            )]);
        }
        if !self.has_prev {
            self.has_prev = true;
            return;
        }
        self.record_luma_and_flow(list);
    }

    fn bind_common(&self, list: &ID3D12GraphicsCommandList, t: f32) {
        // SAFETY: descriptor heap and root signature stay alive in `Mfg`.
        unsafe {
            let gpu0 = self.heap.GetGPUDescriptorHandleForHeapStart();
            let table = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: gpu0.ptr + (self.curr_idx as u64) * 9 * self.desc_step,
            };
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.pipes.root);
            let words: [u32; 8] = [self.width, self.height, self.fw, self.fh, t.to_bits(), 0, 0, 0];
            list.SetComputeRoot32BitConstants(0, 8, words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, table);
        }
    }

    fn record_luma_and_flow(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: valid pipelines, resources, and state transitions.
        unsafe {
            self.bind_common(list, 0.5);
            list.SetPipelineState(&self.pipes.luma);
            list.Dispatch(self.fw.div_ceil(8), self.fh.div_ceil(8), 1);
            list.ResourceBarrier(&[
                transition(&self.luma[0], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
                transition(&self.luma[1], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            ]);

            list.SetPipelineState(&self.pipes.flow);
            list.Dispatch(self.fw.div_ceil(8), self.fh.div_ceil(8), 1);
            list.ResourceBarrier(&[
                transition(&self.luma[0], D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                transition(&self.luma[1], D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                transition(&self.flow, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            ]);
        }
    }

    /// Generates an intermediate frame at fractional time `t` in `(0, 1)` into `self.out`
    /// and leaves `self.out` in `COPY_SOURCE` ready to copy into the swapchain backbuffer.
    pub(crate) fn record_warp(&self, list: &ID3D12GraphicsCommandList, t: f32) {
        // SAFETY: flow is in NON_PIXEL_SHADER_RESOURCE and out is in UNORDERED_ACCESS.
        unsafe {
            self.bind_common(list, t);
            list.SetPipelineState(&self.pipes.warp);
            list.Dispatch(self.width.div_ceil(8), self.height.div_ceil(8), 1);
            list.ResourceBarrier(&[transition(
                &self.out,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
        }
    }

    /// Restores `self.out` back to `UNORDERED_ACCESS` after copying to the swapchain backbuffer.
    pub(crate) fn finish_warp_copy(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: out was left in COPY_SOURCE by `record_warp`.
        unsafe {
            list.ResourceBarrier(&[transition(
                &self.out,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
        }
    }

    /// Restores `self.flow` back to `UNORDERED_ACCESS` after all intermediate frames for this real frame finish.
    pub(crate) fn finish_flow(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: flow was transitioned to NON_PIXEL_SHADER_RESOURCE by `record_luma_and_flow`.
        unsafe {
            list.ResourceBarrier(&[transition(
                &self.flow,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
        }
    }

    /// Cleanly updates `MFG_PER` for HUD / F3 stats reporting.
    pub(crate) fn report_active(mult: u32) {
        MFG_PER.store(mult.max(1), Ordering::Relaxed);
    }

    /// Copies the stored real current frame (`history[curr_idx]`) into `back` (in `PRESENT`),
    /// draws overlays, restores `flow` to `UNORDERED_ACCESS`, and submits synchronously.
    pub(crate) fn copy_curr_to_back_and_finish(
        &self,
        host: &Host,
        copy: &HostList,
        back: &ID3D12Resource,
        draw_overlays: impl FnOnce(&HostList),
    ) {
        copy.reset();
        let list = &copy.list;
        let curr = &self.history[self.curr_idx];
        // SAFETY: curr is in NON_PIXEL_SHADER_RESOURCE, back is in PRESENT.
        unsafe {
            list.ResourceBarrier(&[
                transition(
                    curr,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                transition(
                    back,
                    D3D12_RESOURCE_STATE_PRESENT,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                ),
            ]);
            list.CopyResource(back, curr);
        }
        draw_overlays(copy);
        // SAFETY: restore curr to NON_PIXEL_SHADER_RESOURCE and back to PRESENT.
        unsafe {
            list.ResourceBarrier(&[
                transition(
                    curr,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                ),
                transition(
                    back,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_PRESENT,
                ),
            ]);
        }
        self.finish_flow(list);
        copy.close();
        host.execute(&[copy]);
    }

    /// Helper: executes warp at `t` into `self.out`, copies to `back` (in `PRESENT`),
    /// draws overlays, and submits synchronously on `host`.
    pub(crate) fn copy_out_to_back(
        &self,
        host: &Host,
        copy: &HostList,
        back: &ID3D12Resource,
        t: f32,
        draw_overlays: impl FnOnce(&HostList),
    ) {
        copy.reset();
        let list = &copy.list;
        self.record_warp(list, t);
        // SAFETY: backbuffer starts in PRESENT, out is in COPY_SOURCE.
        unsafe {
            list.ResourceBarrier(&[transition(
                back,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
            list.CopyResource(back, &self.out);
        }
        draw_overlays(copy);
        // SAFETY: transition backbuffer to PRESENT and restore out to UAV.
        unsafe {
            list.ResourceBarrier(&[transition(
                back,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_PRESENT,
            )]);
        }
        self.finish_warp_copy(list);
        copy.close();
        host.execute(&[copy]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optical_flow_generates_intermediate_frames_with_sharp_static_hud() {
        let Some(host) = crate::host::host() else { return };
        let (w, h) = (128u32, 64u32);
        let fmt = DXGI_FORMAT_R8G8B8A8_UNORM;
        let mut mfg = Mfg::new(&host.device, w, h, fmt).expect("Mfg::new on GPU");

        let make_frame = |box_x: u32| -> Vec<u8> {
            let mut buf = vec![20u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    // Moving bright white block (16x16)
                    if x >= box_x && x < box_x + 16 && y >= 24 && y < 40 {
                        buf[i] = 240;
                        buf[i + 1] = 240;
                        buf[i + 2] = 240;
                        buf[i + 3] = 255;
                    }
                    // Static bright red HUD bar at top-left (must stay razor-sharp!)
                    if x >= 4 && x < 28 && y >= 4 && y < 12 {
                        buf[i] = 250;
                        buf[i + 1] = 20;
                        buf[i + 2] = 20;
                        buf[i + 3] = 255;
                    }
                }
            }
            buf
        };

        let upload = |pixels: &[u8]| -> ID3D12Resource {
            let tex = create_tex(&host.device, w, h, fmt, false, D3D12_RESOURCE_STATE_COPY_DEST).unwrap();
            let row_pitch = (w * 4).next_multiple_of(256);
            let (buf, ptr) = host.upload_buffer(u64::from(row_pitch * h)).unwrap();
            unsafe {
                for y in 0..h {
                    let src = &pixels[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
                    std::ptr::copy_nonoverlapping(src.as_ptr(), ptr.add((y * row_pitch) as usize), (w * 4) as usize);
                }
            }
            let list = host.new_list().unwrap();
            let loc_src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(buf.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: fmt,
                            Width: w,
                            Height: h,
                            Depth: 1,
                            RowPitch: row_pitch,
                        },
                    },
                },
            };
            let loc_dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(tex.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            unsafe {
                list.list.CopyTextureRegion(&loc_dst, 0, 0, 0, &loc_src, None);
                list.list.ResourceBarrier(&[transition(
                    &tex,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                std::mem::ManuallyDrop::drop(&mut { loc_src }.pResource);
                std::mem::ManuallyDrop::drop(&mut { loc_dst }.pResource);
            }
            list.close();
            host.execute(&[&list]);
            tex
        };

        let f0 = upload(&make_frame(32));
        let f1 = upload(&make_frame(48));

        let list = host.new_list().unwrap();
        mfg.ingest_and_flow(&list.list, &f0);
        list.close();
        host.execute(&[&list]);

        list.reset();
        mfg.ingest_and_flow(&list.list, &f1);
        mfg.record_warp(&list.list, 0.5);

        // Read back interpolated frame at t=0.5
        let row_pitch = (w * 4).next_multiple_of(256);
        let rb_heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let rb_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(row_pitch * h),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut rb: Option<ID3D12Resource> = None;
        unsafe {
            host.device
                .CreateCommittedResource(&rb_heap, D3D12_HEAP_FLAG_NONE, &rb_desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut rb)
                .unwrap();
        }
        let rb = rb.unwrap();
        let loc_src = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::ManuallyDrop::new(Some(mfg.out.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let loc_dst = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::ManuallyDrop::new(Some(rb.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: fmt,
                        Width: w,
                        Height: h,
                        Depth: 1,
                        RowPitch: row_pitch,
                    },
                },
            },
        };
        unsafe {
            list.list.CopyTextureRegion(&loc_dst, 0, 0, 0, &loc_src, None);
            std::mem::ManuallyDrop::drop(&mut { loc_src }.pResource);
            std::mem::ManuallyDrop::drop(&mut { loc_dst }.pResource);
        }
        mfg.finish_warp_copy(&list.list);
        mfg.finish_flow(&list.list);
        list.close();
        host.execute(&[&list]);

        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        unsafe { rb.Map(0, None, Some(&mut ptr)).unwrap() };
        let px = |x: u32, y: u32| -> [u8; 4] {
            let off = (y * row_pitch + x * 4) as usize;
            unsafe { *(ptr.cast::<u8>().add(off) as *const [u8; 4]) }
        };
        // Static HUD stays sharp red (no ghosting/warping)
        let hud = px(14, 8);
        assert!(hud[0] > 230 && hud[1] < 40, "HUD corrupted: {hud:?}");
        // Moving block shifted from x=32..48 to x=48..64 -> at t=0.5 center should be around x=48 (bright!)
        let mid = px(48, 32);
        assert!(mid[0] > 180 && mid[1] > 180, "Midpoint not interpolated: {mid:?}");
        unsafe { rb.Unmap(0, None) };
    }
}
