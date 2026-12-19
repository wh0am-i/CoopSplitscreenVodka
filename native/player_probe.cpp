// SPDX-License-Identifier: GPL-3.0-or-later
#include "player_probe.hpp"

#include <windows.h>
#include <shvi/natives_full.hpp>
#include <shvi/shvi.hpp>
#include <cstdio>
#include <string_view>

namespace coop {
namespace {
namespace N = shvi::nativedb;
bool indexed_player{}, other_protagonist{}, aim_camera{}, camera_coords{}, camera_fov{}, shooting{}, weapon_ready{};
bool control_pressed{}, free_aim{};

// VODKA 0.8.1 native_actions.rs uses lowercase JOAAT action identifiers.
constexpr std::uint32_t action_id(const char* name) {
    std::uint32_t hash = 0;
    while (*name) {
        hash += static_cast<unsigned char>(*name++);
        hash += hash << 10;
        hash ^= hash >> 6;
    }
    hash += hash << 3;
    hash ^= hash >> 11;
    return hash + (hash << 15);
}
static_assert(action_id("input_jump") == 0xd9d0e1c0);

const char* tri(int value) {
    return value < 0 ? "unknown" : (value ? "yes" : "no");
}

std::uint64_t sdl_trigger(unsigned index) {
    using ReadTrigger = std::uint64_t (*)(std::uint32_t);
    static ReadTrigger read{};
    if (!read) {
        wchar_t path[32768];
        constexpr std::wstring_view suffix = L"\\SDL3.dll";
        const auto len = GetEnvironmentVariableW(L"LARP_SDL_PATH", path, DWORD(std::size(path)));
        if (!len || len >= std::size(path) - suffix.size()) return 0;
        suffix.copy(path + len, suffix.size());
        path[len + suffix.size()] = 0;
        const auto module = GetModuleHandleW(path);
        if (module) read = reinterpret_cast<ReadTrigger>(
            GetProcAddress(module, "coop_splitscreen_vodka_read_sdl_trigger_v1"));
    }
    return read ? read(index) : 0;
}
}

bool ProbeNativesAvailable(const shvi_api* api) {
    const auto has = [api](const char* name) { return api->native_exists(shvi::sdk::EngineHash(name)); };
    indexed_player = has("GET_PLAYER_INDEX") && has("GET_PLAYER_PED");
    other_protagonist = has("VI_GET_SECONDARY_PLAYER_PED");
    aim_camera = has("IS_AIM_CAM_ACTIVE");
    camera_coords = has("GET_GAMEPLAY_CAM_COORD");
    camera_fov = has("GET_GAMEPLAY_CAM_FOV");
    shooting = has("IS_PED_SHOOTING");
    weapon_ready = has("IS_PED_WEAPON_READY_TO_SHOOT");
    control_pressed = has("IS_CONTROL_PRESSED");
    free_aim = has("IS_PLAYER_FREE_AIMING");
    return has("PLAYER_PED_ID") && has("DOES_ENTITY_EXIST") && has("IS_GAMEPLAY_CAM_RENDERING");
}

bool SameActor(shvi_entity_ref a, shvi_entity_ref b) {
    return (a.lo || a.hi) && a.lo == b.lo && a.hi == b.hi;
}

shvi_entity_ref OtherProtagonist() {
    return other_protagonist ? N::PLAYER::VI_GET_SECONDARY_PLAYER_PED() : shvi_entity_ref{};
}

void PlayerProbe::sample(const InputFrame& frame, bool fresh, bool menu, shvi_entity_ref primary,
                         shvi_entity_ref temporary, std::uint64_t now) {
    const auto exists = [](shvi_entity_ref actor) {
        return (actor.lo || actor.hi) && N::ENTITY::DOES_ENTITY_EXIST(actor);
    };
    const bool has_p1 = exists(primary), has_temporary = exists(temporary);
    const int aim = has_p1 && aim_camera ? int(N::CAM::IS_AIM_CAM_ACTIVE()) : -1;
    const auto fired = [&](shvi_entity_ref actor, bool valid) {
        return valid && shooting ? int(N::PED::IS_PED_SHOOTING(actor)) : -1;
    };
    const int shot_p1 = fired(primary, has_p1), shot_p2 = fired(temporary, has_temporary);
    const auto& p1 = frame.players[0];
    const auto& p2 = frame.players[1];
    const bool testing = fresh && p1.reserved == test_p2_on_story;
    const auto pressed = [&](std::uint32_t action) {
        return control_pressed && has_p1 ? int(N::PAD::IS_CONTROL_PRESSED(0, action)) : -1;
    };
    const int aim_button = pressed(action_id("input_aim"));
    const int attack_button = pressed(action_id("input_attack"));
    const int index = indexed_player && has_p1 ? N::PLAYER::GET_PLAYER_INDEX() : -1;
    const int aiming = index >= 0 && free_aim ? int(N::PLAYER::IS_PLAYER_FREE_AIMING(index)) : -1;
    const unsigned flags = unsigned(aim == 1) | unsigned(shot_p1 == 1) << 1 |
        unsigned(shot_p2 == 1) << 2 | unsigned(p1.left_trigger > 30) << 3 |
        unsigned(p1.right_trigger > 30) << 4 | unsigned(p2.left_trigger > 30) << 5 |
        unsigned(p2.right_trigger > 30) << 6 | unsigned(menu) << 7 | unsigned(frame.focused != 0) << 8 |
        unsigned(fresh) << 9 | unsigned(has_p1) << 10 | unsigned(has_temporary) << 11 |
        unsigned(testing) << 12 | unsigned(aim_button == 1) << 13 |
        unsigned(attack_button == 1) << 14 | unsigned(aiming == 1) << 15;
    if (initialized_ && now < next_report_ && (flags == previous_flags_ || now < next_transition_)) return;
    initialized_ = true;
    previous_flags_ = flags;
    next_report_ = now + 1000;
    next_transition_ = now + 100;
    const auto other = OtherProtagonist();
    const auto indexed_actor = index >= 0 ? N::PLAYER::GET_PLAYER_PED(index) : shvi_entity_ref{};
    const auto ready = [&](shvi_entity_ref actor, bool valid) {
        return valid && weapon_ready ? int(N::WEAPON::IS_PED_WEAPON_READY_TO_SHOOT(actor)) : -1;
    };
    const auto sdl_lt = sdl_trigger(0), sdl_rt = sdl_trigger(1);
    const auto value = [](std::uint64_t sample) { return sample & 0x100 ? int(sample & 0xff) : -1; };
    char line[620];
    std::snprintf(line, sizeof(line),
        "coop-diag input ms=%llu seq=%u fresh=%d focus=%u menu=%d "
        "p1_slot=%u p1_connected=%u p1_lt=%u p1_rt=%u p1_look=%d,%d "
        "p2_slot=%u p2_connected=%u p2_lt=%u p2_rt=%u p2_look=%d,%d sdl_lt=%d:%u sdl_rt=%d:%u",
        now, frame.sequence, int(fresh), frame.focused, int(menu),
        unsigned(p1.slot), unsigned(p1.connected), unsigned(p1.left_trigger), unsigned(p1.right_trigger),
        int(p1.right_x), int(p1.right_y), unsigned(p2.slot), unsigned(p2.connected),
        unsigned(p2.left_trigger), unsigned(p2.right_trigger), int(p2.right_x), int(p2.right_y),
        value(sdl_lt), unsigned(sdl_lt >> 32), value(sdl_rt), unsigned(sdl_rt >> 32));
    shvi::api()->log(line);
    std::snprintf(line, sizeof(line),
        "coop-diag player seq=%u p1=%s local_index=%d index_owner=%s other_story_actor=%s "
        "temporary_actor=%s p2_coop_route=%s aim_action=%s attack_action=%s free_aim=%s aim_camera_global=%s "
        "p1_weapon_ready=%s p1_shooting=%s temporary_weapon_ready=%s temporary_shooting=%s",
        frame.sequence, tri(has_p1), index, SameActor(indexed_actor, primary) ? "p1" :
        SameActor(indexed_actor, temporary) ? "temporary" : SameActor(indexed_actor, other) ? "other_story" : "unknown",
        tri(other_protagonist ? int(exists(other)) : -1), tri(has_temporary),
        testing ? "story_device" : "sample_only", tri(aim_button), tri(attack_button), tri(aiming), tri(aim),
        tri(ready(primary, has_p1)), tri(shot_p1), tri(ready(temporary, has_temporary)), tri(shot_p2));
    shvi::api()->log(line);
    if (has_p1 && camera_coords && N::CAM::IS_GAMEPLAY_CAM_RENDERING()) {
        const auto camera = N::CAM::GET_GAMEPLAY_CAM_COORD();
        const auto fov = camera_fov ? N::CAM::GET_GAMEPLAY_CAM_FOV() : -1.0f;
        std::snprintf(line, sizeof(line), "coop-diag gameplay_camera seq=%u eye=%.2f,%.2f,%.2f fov=%.2f",
            frame.sequence, camera.x, camera.y, camera.z, fov);
        shvi::api()->log(line);
    }
}
}
