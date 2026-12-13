// SPDX-License-Identifier: GPL-3.0-or-later
#include "viewport_camera.hpp"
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
void (*build_frame)(){};
void (*prepare_scene)(const EnginePose*, float, float, const Lane*){};
void (*build_frustum)(void*, const Frustum*, const Lane*, const Lane*, const Lane*, const Lane*){};
void (*apply_view)(void*, const CameraInput*){};

struct Request { std::uint64_t ticket; ViewPose pose; };
struct Frame { Request request; bool scene, frustum, applied; };
SRWLOCK request_lock = SRWLOCK_INIT;
Request request{};
thread_local Frame* drawing = nullptr;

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

void build() {
    Frame frame{};
    AcquireSRWLockShared(&request_lock);
    if (display.load() && GetTickCount64() - heartbeat.load() <= 750) frame.request = request;
    ReleaseSRWLockShared(&request_lock);
    auto* previous = drawing;
    drawing = frame.request.ticket ? &frame : nullptr;
    build_frame();
    drawing = previous;
    if (!frame.request.ticket) return;
    AcquireSRWLockShared(&request_lock);
    if (request.ticket == frame.request.ticket) {
        viewport_passes.store(unsigned(frame.scene) | (unsigned(frame.frustum) << 1) |
            (unsigned(frame.applied) << 2), std::memory_order_relaxed);
        // Capture only frames that ran the main view through both its
        // scene setup and culling, and published that same pose.
        confirmed.store((frame.scene && frame.frustum && frame.applied) ? request.ticket : 0);
    }
    ReleaseSRWLockShared(&request_lock);
}

void prepare(const EnginePose* pose, float fov, float scale, const Lane* focus) {
    if (!drawing || !pose || !from(_ReturnAddress(), prepare_call)) {
        prepare_scene(pose, fov, scale, focus);
        return;
    }
    drawing->scene = true;
    if (!(drawing->request.ticket & 1)) {
        prepare_scene(pose, fov, scale, focus);
        return;
    }
    auto copy = *pose;
    pose_into(copy, drawing->request.pose);
    prepare_scene(&copy, fov, scale, focus);
}

void frustum(void* output, const Frustum* input, const Lane* horizontal,
             const Lane* vertical, const Lane* plane, const Lane* options) {
    if (!drawing || !input || !from(_ReturnAddress(), frustum_call)) {
        build_frustum(output, input, horizontal, vertical, plane, options);
        return;
    }
    drawing->frustum = true;
    if (!(drawing->request.ticket & 1)) {
        build_frustum(output, input, horizontal, vertical, plane, options);
        return;
    }
    auto copy = *input;
    const auto& pose = drawing->request.pose;
    xyz(copy.right.values, pose.right);
    xyz(copy.up.values, pose.up);
    xyz(copy.backward.values, pose.forward * -1.0f);
    xyz(copy.origin.values, pose.eye);
    build_frustum(output, &copy, horizontal, vertical, plane, options);
}

void apply(void* owner, const CameraInput* input) {
    if (!drawing || !owner || !input || !from(_ReturnAddress(), apply_call) ||
        owner != *reinterpret_cast<void* const*>(game + viewport_owner)) {
        apply_view(owner, input);
        return;
    }
    drawing->applied = true;
    if (!(drawing->request.ticket & 1)) {
        apply_view(owner, input);
        return;
    }
    auto copy = *input;
    pose_into(copy.pose, drawing->request.pose);
    apply_view(owner, &copy);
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

void RequestViewport(std::uint64_t ticket, const ViewPose& pose) {
    if ((ticket & 1) && !(std::abs(pose.eye.x) < 1000000.0f &&
        std::abs(pose.eye.y) < 1000000.0f && std::isfinite(pose.eye.z))) ticket = 0;
    AcquireSRWLockExclusive(&request_lock);
    request = {ticket, pose};
    confirmed.store(0);
    viewport_passes.store(0, std::memory_order_relaxed);
    ReleaseSRWLockExclusive(&request_lock);
}
}
