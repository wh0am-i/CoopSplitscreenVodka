// SPDX-License-Identifier: GPL-3.0-or-later
#include "dual_view.hpp"
#include "story_state.hpp"

#include <windows.h>
#include <shvi/natives_full.hpp>
#include <shvi/shvi.hpp>

#include <array>
#include <cstdio>

namespace {
namespace N = shvi::nativedb;
using N::Vec3;

// The separately loaded Rust module owns the input ABI. Only the P2 record
// is consumed here; the Story Mode player remains under the host's control.
struct PlayerInput {
    std::uint8_t slot, connected, left_trigger, right_trigger;
    std::uint16_t buttons;
    std::int16_t left_x, left_y, right_x, right_y;
    std::uint16_t reserved;
};
struct InputFrame {
    std::uint32_t sequence, focused;
    std::array<PlayerInput, 4> players;
};
static_assert(sizeof(InputFrame) == 72);
using ReadInputs = int (*)(InputFrame*, std::uint32_t);

constexpr auto kBuild = 1794606036u;
constexpr auto kPedModel = 0xF9B2513AFA3DB54Cull;  // cs_abel, a separate model
constexpr auto kCameraType = 0x019286A9u;          // default_scripted_camera
ReadInputs read_inputs{};
const std::uint8_t* game_image{};

coop::Point point(Vec3 v) { return {v.x, v.y, v.z}; }
Vec3 vec(coop::Point p) { return {p.x, p.y, p.z}; }
bool finite(coop::Point p) { return std::isfinite(p.x) && std::isfinite(p.y) && std::isfinite(p.z); }
bool present(shvi_entity_ref ped) { return (ped.lo || ped.hi) && N::ENTITY::DOES_ENTITY_EXIST(ped); }

void log(const char* text) { shvi::api()->log(text); }
bool gameplay() {
    // Same read-only Story Mode gates as VODKA v0.7.0. The DLL is accepted
    // only for this known game image before these bytes are read.
    const auto* state = static_cast<const volatile std::uint8_t*>(game_image);
    return state[0x09848c01] == 0 && state[0x0abbe2e0] == 0 &&
           state[0x0abbe2e1] == 0 && state[0x07446278] == 0;
}

ReadInputs find_inputs() {
    wchar_t path[32768];
    const DWORD count = GetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", path, DWORD(std::size(path)));
    if (count == 0 || count >= std::size(path)) return nullptr;
    const HMODULE module = GetModuleHandleW(path);
    return module ? reinterpret_cast<ReadInputs>(GetProcAddress(module, "coop_splitscreen_vodka_read_inputs_v1")) : nullptr;
}

class PlayerTwo {
public:
    bool active() const { return camera_ > 0; }

    void start() {
        const auto p1 = N::PLAYER::PLAYER_PED_ID();
        if (!present(p1) || !gameplay() || !N::CAM::IS_GAMEPLAY_CAM_RENDERING()) {
            log("split: enter free-roam gameplay before adding P2");
            return;
        }
        const auto position = point(N::ENTITY::GET_ENTITY_COORDS(p1, true));
        const auto forward = point(N::ENTITY::GET_ENTITY_FORWARD_VECTOR(p1));
        const auto heading = N::ENTITY::GET_ENTITY_HEADING(p1);
        const auto spawn = position + coop::Point{forward.y, -forward.x, 0} * 2.5f;
        if (!finite(spawn) || !std::isfinite(heading)) return;
        const int result = shvi::api()->ped_create(kPedModel, spawn.x, spawn.y, spawn.z, heading, 7000, &actor_);
        if (result != SHVI_OK || !present(actor_) || (actor_.lo == p1.lo && actor_.hi == p1.hi)) {
            actor_ = {};
            char reason[96];
            std::snprintf(reason, sizeof(reason), "split: P2 creation failed (SDK status %d)", result);
            log(reason);
            return;
        }
        log("split: new P2 character created");
        if (!gameplay()) { stop(); return; }
        const auto until = GetTickCount64() + 3000;
        while (shvi::api()->script_owner_tick() != SHVI_OK) {
            if (GetTickCount64() >= until || !gameplay()) {
                log("split: timed out waiting for a camera owner");
                stop();
                return;
            }
            shvi::wait(0);
        }
        camera_ = N::CAM::CREATE_CAMERA(kCameraType, false);
        if (camera_ <= 0) {
            log("split: P2 camera creation failed");
            stop();
            return;
        }
        N::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(actor_, true);
        orbit_.yaw = heading;
        last_tick_ = GetTickCount64();
        last_task_ = 0;
        requested_p2_ = false;
        next_ticket();
        coop::session.fetch_add(1);
        coop::display.store(true);
        log("split: P2 orbit camera ready");
    }

    void stop() {
        coop::display.store(false);
        coop::confirmed.store(0);
        if (requested_p2_) N::CAM::RENDER_SCRIPT_CAMS(false, false, 0, true, false, 0);
        requested_p2_ = false;
        if (camera_ <= 0 && !(actor_.lo || actor_.hi)) return;
        const auto until = GetTickCount64() + 2000;
        while (shvi::api()->script_owner_tick() != SHVI_OK && GetTickCount64() < until) shvi::wait(0);
        if (shvi::api()->script_owner_tick() == SHVI_OK) {
            if (camera_ > 0) N::CAM::DESTROY_CAM(camera_, false);
            if (present(actor_)) N::PED::DELETE_PED(shvi_p2u(&actor_));
        } else {
            log("split: cleanup will be retried when the game assigns a script owner");
            cleanup_pending_ = true;
            return;
        }
        camera_ = 0;
        actor_ = {};
        moving_ = false;
        cleanup_pending_ = false;
    }

    void update() {
        if (cleanup_pending_) {
            if (shvi::api()->script_owner_tick() == SHVI_OK) stop();
            return;
        }
        if (!active()) return;
        if (!gameplay() || !present(actor_) || N::PED::IS_PED_DEAD_OR_DYING(actor_, false)) {
            stop();
            return;
        }
        const auto now = GetTickCount64();
        coop::heartbeat.store(now);
        const auto dt = std::min(0.1f, static_cast<float>(now - last_tick_) * 0.001f);
        last_tick_ = now;
        InputFrame frame{};
        if (read_inputs(&frame, sizeof(frame)) == 0 || !frame.focused || !frame.players[1].connected) {
            frame = {};
        }
        const auto& input = frame.players[1];
        const auto feet = point(N::ENTITY::GET_ENTITY_COORDS(actor_, true));
        if (!finite(feet)) { stop(); return; }
        orbit_.look(coop::stick(input.right_x), coop::stick(input.right_y), dt);
        walk(input, feet, now);

        const auto eye = orbit_.eye(feet);
        N::CAM::SET_CAM_COORD(camera_, vec(eye), false);
        N::CAM::POINT_CAM_AT_COORD(camera_, vec(orbit_.focus(feet)));
        N::CAM::SET_CAM_FOV(camera_, 56.0f);

        if (coop::captured.load() == ticket_) {
            requested_p2_ = !requested_p2_;
            N::CAM::SET_CAM_ACTIVE(camera_, requested_p2_);
            N::CAM::RENDER_SCRIPT_CAMS(requested_p2_, false, 0, true, false, 0);
            next_ticket();
        }
        const bool matched = requested_p2_
            ? N::CAM::IS_CAM_RENDERING(camera_) &&
              coop::distance_squared(point(N::CAM::GET_FINAL_RENDERED_CAM_COORD()), eye) < 4.0f
            : N::CAM::IS_GAMEPLAY_CAM_RENDERING() && !N::CAM::IS_CAM_RENDERING(camera_);
        coop::confirmed.store(matched ? ticket_ : 0);
        if (now - ticket_since_ > 3500) {
            log("split: camera or presentation did not acknowledge the requested view");
            stop();
        }
    }

    bool pending() const { return cleanup_pending_; }

private:
    void next_ticket() {
        coop::confirmed.store(0);
        ticket_ = (++generation_ << 1) | std::uint64_t(requested_p2_);
        ticket_since_ = GetTickCount64();
    }

    void walk(PlayerInput input, coop::Point feet, std::uint64_t now) {
        const float x = coop::stick(input.left_x), y = coop::stick(input.left_y);
        const float amount = std::hypot(x, y);
        if (amount < 0.04f) {
            if (moving_) N::TASK::TASK_STAND_STILL(actor_, 250);
            moving_ = false;
            return;
        }
        if (moving_ && now - last_task_ < 95) return;
        const float pace = (input.buttons & 0x0040) ? 2.8f : std::max(0.8f, std::min(1.0f, amount) * 1.9f);
        const auto direction = (orbit_.right() * x + orbit_.forward() * y) * (1.0f / amount);
        N::TASK::TASK_GO_TO_COORD_ANY_MEANS(actor_, vec(feet + direction * 2.75f), pace, {}, false, 0, 0.0f);
        last_task_ = now;
        moving_ = true;
    }

    shvi_entity_ref actor_{};
    std::int32_t camera_{};
    std::uint64_t ticket_{}, generation_{}, ticket_since_{}, last_tick_{}, last_task_{};
    bool requested_p2_{}, moving_{}, cleanup_pending_{};
    coop::Orbit orbit_{};
};

void script(void*) {
    PlayerTwo p2;
    std::uint16_t last_command = 0;
    log("split: use the F8 co-op menu to add or remove P2 in free roam");
    for (;;) {
        shvi::wait(0);
        InputFrame frame{};
        if (read_inputs(&frame, sizeof(frame)) != 0 && frame.focused) {
            const auto token = frame.players[1].reserved;
            if ((token >> 1) != 0 && token != last_command) {
                last_command = token;
                if ((token & 1) == 0) {
                    if (p2.active() || p2.pending()) p2.stop();
                } else if (frame.players[0].slot >= 1 && frame.players[0].slot <= 4 &&
                           frame.players[0].connected && frame.players[1].slot == 5 &&
                           frame.players[1].connected) {
                    if (!p2.active() && !p2.pending()) p2.start();
                } else {
                    log("split: unsupported or disconnected player devices");
                }
            }
        }
        p2.update();
    }
}
}

extern "C" SHVI_PLUGIN_EXPORT int shvi_plugin_load(const shvi_api* api) {
    if (!shvi_api_compatible(api) || !SHVI_API_HAS(api, game_image) ||
        !SHVI_API_HAS(api, ped_create) || !SHVI_API_HAS(api, script_owner_tick) ||
        !SHVI_API_HAS(api, present_register) || api->game_build() != kBuild) {
        return SHVI_E_UNSUPPORTED;
    }
    shvi::api() = api;
    std::size_t image_size = 0;
    game_image = static_cast<const std::uint8_t*>(api->game_image(&image_size));
    if (!game_image || image_size != 184995840) return SHVI_E_UNSUPPORTED;
    read_inputs = find_inputs();
    if (!read_inputs) {
        log("split: input ABI export unavailable");
        return SHVI_E_NOT_READY;
    }
    for (const char* name : {
        "PLAYER_PED_ID", "DOES_ENTITY_EXIST", "GET_ENTITY_COORDS", "GET_ENTITY_FORWARD_VECTOR",
        "GET_ENTITY_HEADING", "IS_GAMEPLAY_CAM_RENDERING", "CREATE_CAMERA", "SET_CAM_ACTIVE",
        "SET_CAM_COORD", "SET_CAM_FOV", "POINT_CAM_AT_COORD", "RENDER_SCRIPT_CAMS", "DESTROY_CAM",
        "IS_CAM_RENDERING", "GET_FINAL_RENDERED_CAM_COORD", "DELETE_PED", "IS_PED_DEAD_OR_DYING",
        "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", "TASK_GO_TO_COORD_ANY_MEANS", "TASK_STAND_STILL",
    }) {
        if (!api->native_exists(shvi::sdk::EngineHash(name))) {
            char message[140];
            std::snprintf(message, sizeof(message), "split: native unavailable: %s", name);
            log(message);
            return SHVI_E_UNSUPPORTED;
        }
    }
    const int result = api->present_register(coop::Present, nullptr);
    if (result != SHVI_OK) return result;
    const int registered = api->script_register(SHVI_THIS_MODULE, script, nullptr);
    if (registered != SHVI_OK) {
        api->present_unregister(coop::Present, nullptr);
        return registered;
    }
    return SHVI_OK;
}
