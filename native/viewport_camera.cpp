// SPDX-License-Identifier: GPL-3.0-or-later
#include "viewport_camera.hpp"
#include "frame_trace.hpp"
#include "story_state.hpp"

#include <windows.h>
#include <intrin.h>
#include <shvi/shvi.hpp>
#include <cstring>

namespace coop {
namespace {
// Game build 1794606036. The 4PlayersCoop viewport bridge identified
// these render call sites. This module scopes a separate pose to one
// render frame and leaves the scene's player-control camera untouched.
constexpr std::size_t build_frame_rva = 0xa81940;
constexpr std::size_t prepare_scene_rva = 0x11c68f0;
constexpr std::size_t frustum_rva = 0x11c6ca0;
constexpr std::size_t apply_view_rva = 0x874e80;
constexpr std::size_t prepare_call = 0xa81ae1;
constexpr std::size_t frustum_call = 0x11c6c34;
constexpr std::size_t apply_call = 0x4a24896;
constexpr std::size_t viewport_owner = 0xa94d9f0;

struct PackedPosition {
    float x, y, z;
    std::int16_t sector_x, sector_y;
};
struct alignas(16) EnginePose {
    float axes[3][4];
    PackedPosition position;
};
struct alignas(16) CameraInput {
    EnginePose pose;
    std::byte remaining[0x70];
};
struct alignas(16) Lane { float values[4]; };
struct alignas(16) Frustum { Lane right, up, backward, origin; };
static_assert(sizeof(EnginePose) == 0x40 && sizeof(CameraInput) == 0xb0);

const std::uint8_t* game{};
std::size_t game_size{};
void (*build_frame)(){};
void (*prepare_scene)(const EnginePose*, float, float, const Lane*){};
void (*build_frustum)(void*, const Frustum*, const Lane*, const Lane*, const Lane*, const Lane*){};
void (*apply_view)(void*, const CameraInput*){};

struct Request { std::uint64_t ticket; ViewPose pose; PoseChange change; };
struct Frame { Request request; bool scene, frustum, applied; ViewObservation observation; };
SRWLOCK request_lock = SRWLOCK_INIT;
Request request{};
thread_local Frame* drawing = nullptr;
std::atomic<RenderView> rendered_view{RenderView::Story}, upscaled_view{RenderView::Story};
using Dispatch = std::uint32_t (WINAPI*)(void**, const std::uint8_t*);
Dispatch dispatch_upscaler{};

bool from(const void* address, std::size_t call) { return address == game + call + 5; }

void xyz(float (&output)[4], Point value) {
    output[0] = value.x;
    output[1] = value.y;
    output[2] = value.z;
}

void pose_into(EnginePose& target, const ViewPose& pose) {
    xyz(target.axes[0], pose.right);
    xyz(target.axes[1], pose.forward);
    xyz(target.axes[2], pose.up);
    target.position.sector_x = static_cast<std::int16_t>(std::round(pose.eye.x / 32.0f));
    target.position.sector_y = static_cast<std::int16_t>(std::round(pose.eye.y / 32.0f));
    target.position.x = pose.eye.x - 32.0f * target.position.sector_x;
    target.position.y = pose.eye.y - 32.0f * target.position.sector_y;
    target.position.z = pose.eye.z;
}

Point rotate(Point p) { return {-p.y, p.x, p.z}; }

ViewPose read_pose(const EnginePose& pose) {
    const auto axis = [&](unsigned i) {
        return Point{pose.axes[i][0], pose.axes[i][1], pose.axes[i][2]};
    };
    const auto& pos = pose.position;
    return {{pos.x + 32.0f * pos.sector_x, pos.y + 32.0f * pos.sector_y, pos.z}, axis(0), axis(1), axis(2)};
}

PoseChange change_for(const Request& request) {
    return (request.ticket & 1) ? request.change : PoseChange::None;
}

void change_pose(EnginePose& pose, const Request& request) {
    const auto change = change_for(request);
    if (change == PoseChange::None) return;
    auto next = change == PoseChange::Replace ? request.pose : read_pose(pose);
    if (change == PoseChange::Turn) {
        next.right = rotate(next.right);
        next.forward = rotate(next.forward);
        next.up = rotate(next.up);
    }
    if (change == PoseChange::Offset) next.eye.x += 12.0f;
    pose_into(pose, next);
}

void build() {
    Frame frame{};
    AcquireSRWLockShared(&request_lock);
    if (display.load() && GetTickCount64() - heartbeat.load() <= 750) frame.request = request;
    ReleaseSRWLockShared(&request_lock);
    auto* previous = drawing;
    drawing = frame.request.ticket ? &frame : nullptr;
    if (!drawing) rendered_view.store(RenderView::Story);
    build_frame();
    drawing = previous;
    if (!frame.request.ticket) return;
    AcquireSRWLockShared(&request_lock);
    if (request.ticket == frame.request.ticket) {
        frame.observation.passes = unsigned(frame.scene) | (unsigned(frame.frustum) << 1) |
            (unsigned(frame.applied) << 2);
        viewport_passes.store(frame.observation.passes, std::memory_order_relaxed);
        // Capture only frames that ran the main view through both its
        // scene setup and culling, and published that same pose.
        confirmed.store((frame.scene && frame.frustum && frame.applied) ? request.ticket : 0);
        if (uses_viewport(experiment)) {
            frame.observation.ticket = request.ticket;
            ObserveView(frame.observation);
        }
    }
    ReleaseSRWLockShared(&request_lock);
}

void prepare(const EnginePose* pose, float fov, float scale, const Lane* focus) {
    if (!drawing || !pose || !from(_ReturnAddress(), prepare_call)) {
        prepare_scene(pose, fov, scale, focus);
        return;
    }
    drawing->scene = true;
    drawing->observation.scene_fov = fov;
    if (change_for(drawing->request) == PoseChange::None) {
        prepare_scene(pose, fov, scale, focus);
        return;
    }
    auto copy = *pose;
    change_pose(copy, drawing->request);
    prepare_scene(&copy, fov, scale, focus);
}

void frustum(void* output, const Frustum* input, const Lane* horizontal,
             const Lane* vertical, const Lane* plane, const Lane* options) {
    if (!drawing || !input || !from(_ReturnAddress(), frustum_call)) {
        build_frustum(output, input, horizontal, vertical, plane, options);
        return;
    }
    drawing->frustum = true;
    const auto change = change_for(drawing->request);
    if (change == PoseChange::None) {
        build_frustum(output, input, horizontal, vertical, plane, options);
        return;
    }
    auto copy = *input;
    const auto& pose = drawing->request.pose;
    if (change == PoseChange::Replace) {
        xyz(copy.right.values, pose.right);
        xyz(copy.up.values, pose.up);
        xyz(copy.backward.values, pose.forward * -1.0f);
        xyz(copy.origin.values, pose.eye);
    } else if (change == PoseChange::Offset) {
        copy.origin.values[0] += 12.0f;
    } else {
        for (auto* lane : {&copy.right, &copy.up, &copy.backward}) {
            xyz(lane->values, rotate({lane->values[0], lane->values[1], lane->values[2]}));
        }
    }
    build_frustum(output, &copy, horizontal, vertical, plane, options);
}

void apply(void* owner, const CameraInput* input) {
    if (!owner || !input || !from(_ReturnAddress(), apply_call) ||
        owner != *reinterpret_cast<void* const*>(game + viewport_owner)) {
        apply_view(owner, input);
        return;
    }
    if (!drawing) {
        rendered_view.store(RenderView::Story);
        apply_view(owner, input);
        return;
    }
    drawing->applied = true;
    rendered_view.store(drawing->request.ticket & 1 ? RenderView::P2 : RenderView::P1);
    if (change_for(drawing->request) == PoseChange::None) {
        if (uses_viewport(experiment)) {
            const auto pose = read_pose(input->pose);
            drawing->observation.eye = pose.eye;
            drawing->observation.forward = pose.forward;
        }
        apply_view(owner, input);
        return;
    }
    auto copy = *input;
    change_pose(copy.pose, drawing->request);
    if (uses_viewport(experiment)) {
        const auto pose = read_pose(copy.pose);
        drawing->observation.eye = pose.eye;
        drawing->observation.forward = pose.forward;
    }
    apply_view(owner, &copy);
}

std::uint32_t WINAPI dispatch(void** context, const std::uint8_t* description) {
    // VODKA 0.8.1's Scarlett FidelityFX upscale dispatch. All three
    // backends consume the reset flag from the same descriptor.
    constexpr std::uint64_t upscale = 0x00010001;
    constexpr std::size_t reset = 0x198;
    std::uint64_t kind{};
    if (description) std::memcpy(&kind, description, sizeof(kind));
    if (kind != upscale || !context) return dispatch_upscaler(context, description);
    const auto view = rendered_view.load();
    const bool incoming = description[reset] != 0;
    const bool inject = history_cut(upscaled_view.exchange(view), view) && !incoming;
    if (experiment == DiagnosticMode::SameReset) ObserveReset(incoming, inject);
    if (!inject) {
        return dispatch_upscaler(context, description);
    }
    alignas(8) std::uint8_t copy[0x1b0];
    std::memcpy(copy, description, sizeof(copy));
    copy[reset] = 1;
    return dispatch_upscaler(context, copy);
}

bool validated(const std::uint8_t* image, std::size_t size) {
    if (size < viewport_owner + sizeof(void*)) return false;
    const auto matches = [image](std::size_t offset, auto... bytes) {
        const std::uint8_t prefix[]{static_cast<std::uint8_t>(bytes)...};
        return std::memcmp(image + offset, prefix, sizeof(prefix)) == 0;
    };
    const auto call_targets = [image](std::size_t site, std::size_t target) {
        std::int32_t displacement{};
        std::memcpy(&displacement, image + site + 1, sizeof(displacement));
        return image[site] == 0xe8 && std::int64_t(site + 5) + displacement == std::int64_t(target);
    };
    return matches(build_frame_rva, 0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0, 1, 0, 0)
        && matches(prepare_scene_rva, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xa0, 1, 0, 0)
        && matches(frustum_rva, 0x48, 0x81, 0xec, 0xa8, 0, 0, 0)
        && matches(apply_view_rva, 0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x90, 1, 0, 0)
        && call_targets(prepare_call, prepare_scene_rva) && call_targets(frustum_call, frustum_rva)
        && call_targets(apply_call, apply_view_rva);
}
}

bool InstallViewport(const std::uint8_t* image, std::size_t size) {
    const auto* api = shvi::api();
    if (!SHVI_API_HAS(api, game_hook) || !SHVI_API_HAS(api, game_unhook) ||
        !validated(image, size)) return false;
    game = image;
    game_size = size;
    struct Hook { std::size_t offset; void* detour; void** original; };
    const Hook hooks[]{
        {prepare_scene_rva, reinterpret_cast<void*>(prepare), reinterpret_cast<void**>(&prepare_scene)},
        {frustum_rva, reinterpret_cast<void*>(frustum), reinterpret_cast<void**>(&build_frustum)},
        {apply_view_rva, reinterpret_cast<void*>(apply), reinterpret_cast<void**>(&apply_view)},
        {build_frame_rva, reinterpret_cast<void*>(build), reinterpret_cast<void**>(&build_frame)},
    };
    const auto target = [image](std::size_t offset) { return const_cast<std::uint8_t*>(image + offset); };
    unsigned installed = 0;
    for (const auto& hook : hooks) {
        if (api->game_hook(SHVI_THIS_MODULE, target(hook.offset), hook.detour, hook.original) != SHVI_OK) {
            while (installed) api->game_unhook(target(hooks[--installed].offset));
            return false;
        }
        ++installed;
    }
    return true;
}

bool InstallTemporalReset() {
    // VODKA maps the title with a redirected PE import directory. Use
    // only the verified ffxDispatch slot and lookup on this exact build.
    constexpr std::size_t slot = 0x6793fd8, lookup = 0x6792b60, symbol = 0x67973c4;
    constexpr char name[] = "ffxDispatch";
    const auto* api = shvi::api();
    auto install = [&]() {
        if (!game || game_size < symbol + 2 + sizeof(name) ||
            *reinterpret_cast<const std::uint64_t*>(game + lookup) != symbol ||
            std::memcmp(game + symbol + 2, name, sizeof(name)) != 0) return false;
        auto* target = *reinterpret_cast<void* const*>(game + slot);
        MEMORY_BASIC_INFORMATION region{};
        if (!target || !VirtualQuery(target, &region, sizeof(region)) ||
            region.AllocationBase != GetModuleHandleW(nullptr) || region.Type != MEM_IMAGE ||
            !(region.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY))) {
            return false;
        }
        return api->game_hook(SHVI_THIS_MODULE, target, reinterpret_cast<void*>(dispatch),
            reinterpret_cast<void**>(&dispatch_upscaler)) == SHVI_OK;
    };
    const bool installed = install();
    api->log(installed ? "split: upscaler history resets on camera changes"
                       : "split: upscaler dispatch integration unavailable");
    return installed;
}

void RequestViewport(std::uint64_t ticket, const ViewPose& pose, PoseChange change) {
    if (change == PoseChange::Replace && (ticket & 1) && !(std::abs(pose.eye.x) < 1000000.0f &&
        std::abs(pose.eye.y) < 1000000.0f && std::isfinite(pose.eye.z))) ticket = 0;
    AcquireSRWLockExclusive(&request_lock);
    request = {ticket, pose, change};
    confirmed.store(0);
    viewport_passes.store(0, std::memory_order_relaxed);
    ReleaseSRWLockExclusive(&request_lock);
}
}
