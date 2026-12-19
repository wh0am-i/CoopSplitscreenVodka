// SPDX-License-Identifier: GPL-3.0-or-later
#include "dual_view.hpp"
#include "menu_bitmap.hpp"
#include "story_state.hpp"
#include "frame_trace.hpp"

#include <windows.h>
#include <d3d12.h>
#include <d3dcompiler.h>
#include <dxgi1_4.h>
#include <wrl/client.h>
#include <shvi/shvi.hpp>

#include <array>
#include <cstdio>
#include <cstring>

namespace coop {
namespace {
using Microsoft::WRL::ComPtr;

constexpr char shader[] = R"(
Texture2D<float4> Scene : register(t0);
SamplerState SceneSampler : register(s0);
cbuffer Layout : register(b0) { float4 Source; float2 ViewSize; uint Effects; uint Data; };
struct Raster { float4 position : SV_Position; float2 uv : TEXCOORD0; };
Raster vs(uint id : SV_VertexID) {
    Raster p;
    p.uv = float2((id & 1) * 2, (id & 2));
    p.position = float4(p.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return p;
}
float4 ps(Raster p) : SV_Target {
    const float3 mint = float3(0.4, 1, 0.86);
    const float3 purple = float3(0.77, 0.53, 1);
    const float2 center = abs(p.uv - 0.5);
    if ((Effects & 1) && ((center.x < 0.005 && center.y < 0.020 && center.y > 0.008) ||
                    (center.y < 0.006 && center.x < 0.012 && center.x > 0.004))) {
        return float4(mint, 1);
    }
    if (Effects & 2) {
        const float2 wheel = (p.uv - 0.5) * ViewSize / max(1.0, ViewSize.y * 0.38);
        const float radius = length(wheel);
        if (radius < 1 && radius > 0.25) {
            const uint side = wheel.x > 0 ? 1 : 0;
            const bool owned = (Data & (1u << side)) != 0;
            const bool selected = owned && (Data & 4u) == (side << 2);
            const float3 color = side == 0 ? mint : purple;
            const float2 icon = abs(wheel - float2(side == 0 ? -0.62 : 0.62, -0.03));
            const bool barrel = icon.x < (side == 0 ? 0.12 : 0.19) && icon.y < 0.028;
            const bool grip = icon.x < 0.035 && abs(wheel.y - 0.038) < 0.055;
            if ((barrel || grip) && owned) return float4(color, 1);
            const bool edge = radius < 0.28 || radius > 0.965 || abs(wheel.x) < 0.02;
            return float4(color * (owned ? (selected ? (edge ? 0.95 : 0.38) : 0.15) : 0.045), 1);
        }
    }
    if (Effects & 4) {
        const float radius = max(1.0, ViewSize.y * 0.135);
        const float2 radar = (p.uv - float2(0, 1)) * ViewSize / radius - float2(1.24, -1.22);
        const float range = length(radar);
        if (range < 1) {
            const float2 partner = (float2(Data & 255, (Data >> 8) & 255) - 128) / 128;
            if ((Data & 0x10000) && length(radar - partner) < 0.09) return float4(purple, 1);
            if (range < 0.07 || (abs(radar.x) < 0.045 && radar.y < -0.82)) return float4(mint, 1);
            if (range > 0.94 || (range > 0.48 && range < 0.51)) return float4(mint * 0.46, 1);
            return float4(0.026, 0.044, 0.062, 1);
        }
    }
    const float2 uv = Source.xy + p.uv * Source.zw;
    if ((Effects & 8) && (uv.x < 0 || uv.x > 1)) return float4(0.02, 0.018, 0.03, 1);
    return Scene.Sample(SceneSampler, uv);
}
)";

void diagnostic(const char* message) {
    if (const auto* api = shvi::api()) api->log(message);
    else std::fprintf(stderr, "%s\n", message);
}

bool shader_code(const char* entry, const char* profile, ComPtr<ID3DBlob>& bytecode) {
    ComPtr<ID3DBlob> errors;
    const auto result = D3DCompile(shader, sizeof(shader) - 1, "split", nullptr, nullptr,
        entry, profile, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &bytecode, &errors);
    if (FAILED(result) && errors) diagnostic(static_cast<const char*>(errors->GetBufferPointer()));
    return SUCCEEDED(result);
}

void transition(ID3D12GraphicsCommandList& list, ID3D12Resource* texture,
                D3D12_RESOURCE_STATES before, D3D12_RESOURCE_STATES after) {
    D3D12_RESOURCE_BARRIER barrier{};
    barrier.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    barrier.Transition = {texture, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, before, after};
    list.ResourceBarrier(1, &barrier);
}

struct View {
    ComPtr<ID3D12Resource> texture;
    bool initialized{};
    bool fresh{};
    bool wheel{};
};

struct Layout {
    float u{}, v{}, du{1}, dv{1};
    float width{}, height{};
    unsigned effects{}, data{};
};
static_assert(sizeof(Layout) == 8 * sizeof(UINT));

class Compositor {
public:
    bool initialize(ID3D12Device* device, const D3D12_RESOURCE_DESC& back) {
        constexpr UINT descriptor_count = 3;
        D3D12_DESCRIPTOR_HEAP_DESC descriptors{};
        descriptors.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        descriptors.NumDescriptors = descriptor_count;
        descriptors.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
        if (FAILED(device->CreateDescriptorHeap(&descriptors, IID_PPV_ARGS(&heap_)))) return false;
        stride_ = device->GetDescriptorHandleIncrementSize(descriptors.Type);

        D3D12_DESCRIPTOR_RANGE range{D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1, 0, 0, 0};
        D3D12_ROOT_PARAMETER params[2]{};
        params[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
        params[0].DescriptorTable = {1, &range};
        params[0].ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
        params[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
        params[1].Constants = {0, 0, sizeof(Layout) / sizeof(UINT)};
        params[1].ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
        D3D12_STATIC_SAMPLER_DESC sampler{};
        sampler.Filter = D3D12_FILTER_MIN_MAG_MIP_LINEAR;
        sampler.AddressU = sampler.AddressV = sampler.AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
        sampler.ComparisonFunc = D3D12_COMPARISON_FUNC_ALWAYS;
        sampler.MaxLOD = D3D12_FLOAT32_MAX;
        sampler.ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
        D3D12_ROOT_SIGNATURE_DESC root_desc{2, params, 1, &sampler, D3D12_ROOT_SIGNATURE_FLAG_NONE};
        ComPtr<ID3DBlob> root_blob, diagnostic;
        if (FAILED(D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &root_blob, &diagnostic)) ||
            FAILED(device->CreateRootSignature(0, root_blob->GetBufferPointer(), root_blob->GetBufferSize(),
                IID_PPV_ARGS(&root_)))) return false;

        ComPtr<ID3DBlob> vs, ps;
        if (!shader_code("vs", "vs_5_0", vs) || !shader_code("ps", "ps_5_0", ps)) return false;
        D3D12_GRAPHICS_PIPELINE_STATE_DESC pipe{};
        pipe.pRootSignature = root_.Get();
        pipe.VS = {vs->GetBufferPointer(), vs->GetBufferSize()};
        pipe.PS = {ps->GetBufferPointer(), ps->GetBufferSize()};
        auto& blend = pipe.BlendState.RenderTarget[0];
        blend.SrcBlend = blend.SrcBlendAlpha = D3D12_BLEND_ONE;
        blend.DestBlend = blend.DestBlendAlpha = D3D12_BLEND_ZERO;
        blend.BlendOp = blend.BlendOpAlpha = D3D12_BLEND_OP_ADD;
        blend.LogicOp = D3D12_LOGIC_OP_NOOP;
        blend.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        pipe.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        pipe.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        pipe.RasterizerState.DepthClipEnable = TRUE;
        pipe.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_ALWAYS;
        pipe.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        pipe.NumRenderTargets = 1;
        pipe.RTVFormats[0] = back.Format;
        pipe.SampleMask = UINT_MAX;
        pipe.SampleDesc.Count = 1;
        if (FAILED(device->CreateGraphicsPipelineState(&pipe, IID_PPV_ARGS(&pipeline_)))) return false;
        device_ = device;
        dimensions_ = back;
        return true;
    }

    bool matches(ID3D12Device* device, const D3D12_RESOURCE_DESC& back) const {
        return device_ == device && dimensions_.Width == back.Width &&
               dimensions_.Height == back.Height && dimensions_.Format == back.Format;
    }

    void clear() { for (auto& view : views_) view.fresh = false; }

    bool capture(ID3D12GraphicsCommandList& list, ID3D12Resource* back, unsigned side, bool wheel = false) {
        auto& view = views_[side];
        if (!view.texture && !create_texture(view.texture, dimensions_, side)) return false;
        if (view.initialized) transition(list, view.texture.Get(), D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_COPY_DEST);
        transition(list, back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        if (side == 0) {
            list.CopyResource(view.texture.Get(), back);
        } else {
            // P2 samples only the center band. Copy one extra row on
            // each side for bilinear filtering at the crop boundary.
            const auto height = dimensions_.Height;
            const auto slice = horizontal(height, side);
            const auto start = (height - slice.height) / 2;
            const D3D12_BOX crop{0, start ? start - 1 : 0, 0, static_cast<UINT>(dimensions_.Width),
                std::min(height, start + slice.height + 2), 1};
            D3D12_TEXTURE_COPY_LOCATION destination{view.texture.Get(), D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
            D3D12_TEXTURE_COPY_LOCATION source{back, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
            list.CopyTextureRegion(&destination, 0, crop.top, 0, &source, &crop);
        }
        transition(list, back, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        transition(list, view.texture.Get(), D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        view.fresh = view.initialized = true;
        view.wheel = wheel;
        return true;
    }

    bool compose(ID3D12GraphicsCommandList& list, bool legacy_hud = true) {
        if (!views_[0].fresh || !views_[1].fresh) return false;
        const auto w = static_cast<UINT>(dimensions_.Width);
        const auto h = dimensions_.Height;
        bind(list);
        const auto wheel = p2_weapon_wheel.load();
        for (unsigned side = 0; side < 2; ++side) {
            const auto slice = horizontal(h, side);
            const float scale = float(slice.height) / float(h);
            Layout layout{0, (1 - scale) * 0.5f, 1, scale};
            if (side == 0 && views_[0].wheel && legacy_hud) {
                layout = {(1 - 1 / scale) * 0.5f, 0, 1 / scale, 1, 0, 0, 8};
            } else if (side == 1 && legacy_hud) {
                layout.effects = wheel ? 2u : 4u | (p2_aiming.load() ? 1u : 0u);
                layout.data = wheel ? wheel : p2_radar.load();
            }
            draw(list, side, {0, LONG(slice.top), LONG(w), LONG(slice.top + slice.height)},
                 layout);
        }
        if (!views_[0].wheel && legacy_hud) {
            // Restore the native lower-left radar and its blips from P1's
            // uncropped frame. Leave P2's HUD to the independent overlay.
            const LONG margin = std::max(1L, LONG(h * 0.013f));
            const LONG bottom = LONG(horizontal(h, 0).height) - margin;
            const LONG width = std::max(1L, LONG(w * 0.155f));
            const LONG height = std::max(1L, LONG(h * 0.18f));
            if (bottom > height) draw(list, 0, {margin, bottom - height, margin + width, bottom},
                {0, 0.72f, 0.225f, 0.28f});
        }
        return true;
    }

    bool draw_menu(ID3D12GraphicsCommandList& list, const MenuFrame& menu, unsigned back_index) {
        if (!menu_ready_ || menu_revision_ != menu.revision) {
            if (!upload_menu(list, menu, back_index)) return false;
            menu_revision_ = menu.revision;
            menu_ready_ = true;
        }
        const auto w = float(dimensions_.Width), h = float(dimensions_.Height);
        const float scale = std::min({h / 900.0f, w * 0.95f / menu_width, h * 0.92f / menu_height});
        const LONG margin = LONG(h * 0.025f);
        bind(list);
        draw(list, 2, {margin, margin, margin + std::max(1L, LONG(menu_width * scale)),
            margin + std::max(1L, LONG(menu_height * scale))});
        return true;
    }

private:
    bool create_texture(ComPtr<ID3D12Resource>& texture, D3D12_RESOURCE_DESC desc, unsigned slot) {
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        D3D12_HEAP_PROPERTIES properties{};
        properties.Type = D3D12_HEAP_TYPE_DEFAULT;
        properties.CreationNodeMask = properties.VisibleNodeMask = 1;
        if (FAILED(device_->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc,
            D3D12_RESOURCE_STATE_COPY_DEST, nullptr, IID_PPV_ARGS(&texture)))) return false;
        D3D12_SHADER_RESOURCE_VIEW_DESC srv{};
        srv.Format = desc.Format;
        srv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
        srv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        srv.Texture2D.MipLevels = 1;
        auto descriptor = heap_->GetCPUDescriptorHandleForHeapStart();
        descriptor.ptr += slot * stride_;
        device_->CreateShaderResourceView(texture.Get(), &srv, descriptor);
        return true;
    }

    bool upload_menu(ID3D12GraphicsCommandList& list, const MenuFrame& menu, unsigned back_index) {
        if (back_index >= uploads_.size()) return false;
        const auto pixels = MenuBitmap(menu);
        if (pixels.empty()) return false;
        constexpr UINT row_pitch = menu_width * sizeof(std::uint32_t);
        static_assert(row_pitch % D3D12_TEXTURE_DATA_PITCH_ALIGNMENT == 0);
        constexpr UINT64 bytes = row_pitch * menu_height;
        if (!menu_) {
            D3D12_RESOURCE_DESC image{};
            image.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
            image.Width = menu_width;
            image.Height = menu_height;
            image.DepthOrArraySize = image.MipLevels = 1;
            image.SampleDesc.Count = 1;
            image.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            if (!create_texture(menu_, image, 2)) return false;
        }
        // The SDK waits on this back buffer's fence before invoking us.
        auto& upload = uploads_[back_index];
        if (!upload) {
            D3D12_RESOURCE_DESC buffer{};
            buffer.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
            buffer.Width = bytes;
            buffer.Height = buffer.DepthOrArraySize = buffer.MipLevels = 1;
            buffer.SampleDesc.Count = 1;
            buffer.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
            D3D12_HEAP_PROPERTIES properties{};
            properties.Type = D3D12_HEAP_TYPE_UPLOAD;
            properties.CreationNodeMask = properties.VisibleNodeMask = 1;
            if (FAILED(device_->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &buffer,
                D3D12_RESOURCE_STATE_GENERIC_READ, nullptr, IID_PPV_ARGS(&upload)))) return false;
        }
        void* staging = nullptr;
        const D3D12_RANGE no_read{0, 0};
        if (FAILED(upload->Map(0, &no_read, &staging))) return false;
        std::memcpy(staging, pixels.data(), bytes);
        upload->Unmap(0, nullptr);

        D3D12_TEXTURE_COPY_LOCATION source{}, destination{};
        source.pResource = upload.Get();
        source.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        source.PlacedFootprint.Footprint = {DXGI_FORMAT_B8G8R8A8_UNORM, menu_width, menu_height, 1, row_pitch};
        destination.pResource = menu_.Get();
        destination.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        if (menu_ready_) transition(list, menu_.Get(), D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_COPY_DEST);
        list.CopyTextureRegion(&destination, 0, 0, 0, &source, nullptr);
        transition(list, menu_.Get(), D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        return true;
    }

    void bind(ID3D12GraphicsCommandList& list) {
        ID3D12DescriptorHeap* heaps[] = {heap_.Get()};
        list.SetDescriptorHeaps(1, heaps);
        list.SetGraphicsRootSignature(root_.Get());
        list.SetPipelineState(pipeline_.Get());
        list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    }

    void draw(ID3D12GraphicsCommandList& list, unsigned slot, D3D12_RECT area, Layout layout = {}) {
        const D3D12_VIEWPORT viewport{float(area.left), float(area.top), float(area.right - area.left),
            float(area.bottom - area.top), 0.0f, 1.0f};
        auto resource = heap_->GetGPUDescriptorHandleForHeapStart();
        resource.ptr += slot * stride_;
        list.RSSetViewports(1, &viewport);
        list.RSSetScissorRects(1, &area);
        list.SetGraphicsRootDescriptorTable(0, resource);
        layout.width = viewport.Width;
        layout.height = viewport.Height;
        list.SetGraphicsRoot32BitConstants(1, sizeof(layout) / sizeof(UINT), &layout, 0);
        list.DrawInstanced(3, 1, 0, 0);
    }

    std::array<View, 2> views_{};
    std::array<ComPtr<ID3D12Resource>, DXGI_MAX_SWAP_CHAIN_BUFFERS> uploads_{};
    ComPtr<ID3D12Resource> menu_;
    std::uint32_t menu_revision_{};
    bool menu_ready_{};
    ComPtr<ID3D12DescriptorHeap> heap_;
    ComPtr<ID3D12RootSignature> root_;
    ComPtr<ID3D12PipelineState> pipeline_;
    ID3D12Device* device_{};
    D3D12_RESOURCE_DESC dimensions_{};
    UINT stride_{};
};
}

void Present(const shvi_present_info* info, void*) {
    // ScriptHook serializes the callback and drains its queue before a resize
    // or a new swap chain. The snapshot textures live on that same queue.
    static Compositor compositor;
    static CaptureGate gate;
    static IDXGISwapChain3* observed_chain{};
    static std::uint64_t observed_session{};
    static std::array<PresentationSample, 2> copies{};
    static bool reported{}, active{}, menu_drawn{};
    if (!info || !info->swap_chain || !info->device || !info->command_list || info->height < 2) return;
    const auto present_id = presents.fetch_add(1, std::memory_order_relaxed) + 1;
    if (poll_menu_key) poll_menu_key();
    MenuFrame menu{};
    const bool menu_open = read_menu && read_menu(&menu, sizeof(menu)) && menu.selected != 0;
    const bool diagnostic_mode_active = experiment != DiagnosticMode::Off;
    const auto now = GetTickCount64();
    const auto beat = heartbeat.load();
    const bool want_view = display.load() && beat && (now < beat || now - beat <= 750);
    const bool want_split = want_view && (!diagnostic_mode_active || draws_split(experiment));
    if (!want_split) {
        composed.store(false);
        if (active) { gate.reset(); compositor.clear(); active = false; }
    }
    if (!menu_open) menu_drawn = false;
    const auto session_tag = session.load();
    if (session_tag != observed_session) {
        observed_session = session_tag;
        gate.reset();
        copies = {};
        compositor.clear();
        reported = false;
        composed.store(false);
    }

    const auto ticket = confirmed.load();
    if (diagnostic_mode_active && !want_split) {
        if (want_view && uses_viewport(experiment) && gate.ready(ticket) && confirmed.load() == ticket) {
            gate.captured();
            captured.store(ticket);
        }
        ObservePresent({session_tag, present_id, ticket, {}, info->width, info->height, 0, false});
    }
    if (!want_split && !menu_open) return;

    auto* chain = static_cast<IDXGISwapChain3*>(info->swap_chain);
    auto* device = static_cast<ID3D12Device*>(info->device);
    auto& list = *static_cast<ID3D12GraphicsCommandList*>(info->command_list);
    ComPtr<ID3D12Resource> back;
    if (FAILED(chain->GetBuffer(info->back_buffer_index, IID_PPV_ARGS(&back)))) return;
    const auto desc = back->GetDesc();
    if (desc.SampleDesc.Count != 1 || desc.Height != info->height || desc.Width != info->width) return;
    if (chain != observed_chain || !compositor.matches(device, desc)) {
        Compositor next;
        if (!next.initialize(device, desc)) {
            if (!reported) diagnostic("split: could not initialize D3D12 composition");
            reported = true;
            return;
        }
        compositor = std::move(next);
        observed_chain = chain;
        gate.require_another_frame();
        copies = {};
    }
    if (want_split) {
        active = true;
        const bool wheel = !diagnostic_mode_active && p1_weapon_wheel.load();
        const PresentationSample sample{session_tag, present_id, now};
        if (experiment == DiagnosticMode::Duplicate) {
            for (unsigned side = 0; side < 2; ++side) {
                if (!compositor.capture(list, back.Get(), side)) {
                    compositor.clear();
                    copies = {};
                    break;
                }
                copies[side] = sample;
            }
        } else if (gate.ready(ticket) && confirmed.load() == ticket && (!(ticket & 1) || !wheel) &&
            compositor.capture(list, back.Get(), static_cast<unsigned>(ticket & 1), wheel)) {
            gate.captured();
            copies[ticket & 1] = sample;
            captured.store(ticket);
        }
        const bool drew = compositor.compose(list, !diagnostic_mode_active);
        composed.store(drew);
        if (diagnostic_mode_active) {
            ObservePresent({session_tag, present_id, ticket, copies, info->width, info->height,
                static_cast<unsigned>(desc.Format), drew});
        }
        if (drew && !reported) {
            diagnostic("split: horizontal output has independent P1 and P2 captures");
            reported = true;
        }
    }
    if (menu_open && compositor.draw_menu(list, menu, info->back_buffer_index) && !menu_drawn) {
        diagnostic("split: F8 menu drawn into the game back buffer");
        menu_drawn = true;
    }
}
}

#ifdef COOP_GPU_TEST
int main() {
    using Microsoft::WRL::ComPtr;
    ComPtr<IDXGIFactory4> factory;
    ComPtr<IDXGIAdapter> adapter;
    ComPtr<ID3D12Device> device;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) ||
        FAILED(factory->EnumWarpAdapter(IID_PPV_ARGS(&adapter))) ||
        FAILED(D3D12CreateDevice(adapter.Get(), D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&device)))) return 1;

    D3D12_RESOURCE_DESC target{};
    target.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    target.Width = 32;
    target.Height = 25;
    target.DepthOrArraySize = target.MipLevels = 1;
    target.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    target.SampleDesc.Count = 1;
    target.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    D3D12_HEAP_PROPERTIES gpu{};
    gpu.Type = D3D12_HEAP_TYPE_DEFAULT;
    gpu.CreationNodeMask = gpu.VisibleNodeMask = 1;
    ComPtr<ID3D12Resource> back;
    if (FAILED(device->CreateCommittedResource(&gpu, D3D12_HEAP_FLAG_NONE, &target,
        D3D12_RESOURCE_STATE_RENDER_TARGET, nullptr, IID_PPV_ARGS(&back)))) return 2;

    D3D12_DESCRIPTOR_HEAP_DESC rtv_desc{D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1};
    ComPtr<ID3D12DescriptorHeap> rtv;
    D3D12_COMMAND_QUEUE_DESC queue_desc{};
    ComPtr<ID3D12CommandQueue> queue;
    ComPtr<ID3D12CommandAllocator> allocator;
    ComPtr<ID3D12GraphicsCommandList> list;
    if (FAILED(device->CreateDescriptorHeap(&rtv_desc, IID_PPV_ARGS(&rtv))) ||
        FAILED(device->CreateCommandQueue(&queue_desc, IID_PPV_ARGS(&queue))) ||
        FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator))) ||
        FAILED(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator.Get(), nullptr,
            IID_PPV_ARGS(&list)))) return 3;
    const auto handle = rtv->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(back.Get(), nullptr, handle);
    list->OMSetRenderTargets(1, &handle, FALSE, nullptr);
    coop::Compositor split;
    if (!split.initialize(device.Get(), target)) return 4;
    constexpr float red[]{1, 0, 0, 1}, blue[]{0, 0, 1, 1}, green[]{0, 1, 0, 1};
    coop::MenuFrame menu{2, 1, {}};
    if (!split.draw_menu(*list.Get(), menu, 0)) return 15;
    list->ClearRenderTargetView(handle, red, 0, nullptr);
    const D3D12_RECT radar{0, 18, 8, 25};
    list->ClearRenderTargetView(handle, green, 1, &radar);
    if (!split.capture(*list.Get(), back.Get(), 0)) return 16;
    if (split.compose(*list.Get())) return 5;
    list->ClearRenderTargetView(handle, blue, 0, nullptr);
    list->ClearRenderTargetView(handle, green, 1, &radar);
    if (!split.capture(*list.Get(), back.Get(), 1)) return 17;
    coop::p2_weapon_wheel.store(11);
    if (!split.compose(*list.Get())) return 6;
    if (!split.draw_menu(*list.Get(), menu, 0)) return 18;

    UINT64 length = 0;
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint{};
    device->GetCopyableFootprints(&target, 0, 1, 0, &footprint, nullptr, nullptr, &length);
    D3D12_RESOURCE_DESC buffer{};
    buffer.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    buffer.Width = length;
    buffer.Height = buffer.DepthOrArraySize = buffer.MipLevels = 1;
    buffer.SampleDesc.Count = 1;
    buffer.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    auto cpu = gpu;
    cpu.Type = D3D12_HEAP_TYPE_READBACK;
    ComPtr<ID3D12Resource> readback;
    if (FAILED(device->CreateCommittedResource(&cpu, D3D12_HEAP_FLAG_NONE, &buffer,
        D3D12_RESOURCE_STATE_COPY_DEST, nullptr, IID_PPV_ARGS(&readback)))) return 7;
    coop::transition(*list.Get(), back.Get(), D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    D3D12_TEXTURE_COPY_LOCATION source{};
    source.pResource = back.Get();
    source.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    D3D12_TEXTURE_COPY_LOCATION destination{};
    destination.pResource = readback.Get();
    destination.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    destination.PlacedFootprint = footprint;
    list->CopyTextureRegion(&destination, 0, 0, 0, &source, nullptr);
    if (FAILED(list->Close())) return 8;
    ComPtr<ID3D12Fence> fence;
    if (FAILED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)))) return 9;
    ID3D12CommandList* commands[]{list.Get()};
    queue->ExecuteCommandLists(1, commands);
    if (FAILED(queue->Signal(fence.Get(), 1))) return 10;
    HANDLE event = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (!event) return 11;
    const bool done = SUCCEEDED(fence->SetEventOnCompletion(1, event)) &&
                      WaitForSingleObject(event, 8000) == WAIT_OBJECT_0;
    CloseHandle(event);
    if (!done) return 12;

    void* bytes{};
    D3D12_RANGE range{0, static_cast<SIZE_T>(length)};
    if (FAILED(readback->Map(0, &range, &bytes))) return 13;
    const auto pixel = [&](unsigned x, unsigned y) {
        return static_cast<const std::uint8_t*>(bytes) + footprint.Offset + y * footprint.Footprint.RowPitch + x * 4;
    };
    const auto* top = pixel(16, 11);
    const auto* bottom = pixel(16, 12);
    const auto* box = pixel(6, 5);
    const auto* restored_radar = pixel(3, 10);
    const auto* p2_edge = pixel(0, 23);
    const auto* wheel = pixel(13, 17);
    const bool separate = top[0] > 240 && top[2] < 15 && bottom[0] < 15 && bottom[2] > 240;
    const bool menu_composited = box[0] == 12 && box[1] == 8 && box[2] == 25;
    const bool radar_isolated = restored_radar[1] > 240 && restored_radar[2] < 15 && p2_edge[2] > 240;
    const bool wheel_composited = wheel[1] > 50 && wheel[2] < 180;
    const D3D12_RANGE unchanged{0, 0};
    readback->Unmap(0, &unchanged);
    return separate && menu_composited && radar_isolated && wheel_composited ? 0 : 14;
}
#endif
