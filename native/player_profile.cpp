// SPDX-License-Identifier: GPL-3.0-or-later
#include "player_profile.hpp"
#include "viewport_camera.hpp"

#include <shvi/natives_full.hpp>
#include <shvi/shvi.hpp>

namespace coop {
namespace {
namespace N = shvi::nativedb;
using Open = int (*)(std::uint16_t, void*, std::uint32_t);
using Save = int (*)(const void*, std::uint32_t, int);
using Abandon = void (*)();
Open open_profile{};
Save save_profile{};
Abandon abandon_profile{};

constexpr std::array<std::uint64_t, 2> looks{
    0xF9B2513AFA3DB54Cull, // cs_abel
    0x7FC4F554EAF56172ull, // cs_danny
};
constexpr std::array<std::uint32_t, 2> arsenal{0x5595784Fu, 0x5875B5DCu};

bool has_weapon(shvi_entity_ref actor, unsigned index) {
    return N::WEAPON::HAS_PED_GOT_WEAPON(actor, arsenal[index], 0, false);
}

void equip(shvi_entity_ref actor, unsigned index) {
    N::WEAPON::SET_CURRENT_PED_WEAPON(actor, arsenal[index], true, 0, false, false, 4);
}

void grant_weapon(shvi_entity_ref actor, std::uint32_t item) {
    // ScriptHook's documented NativeTask ABI takes the two entity cells,
    // the six-cell item request, then a null cancellation token.
    constexpr auto task_type = 0x8DD851918FCDCCA4ull;
    constexpr auto default_amount = 0xFFFFFFFF00000002ull;
    constexpr auto default_reason = 0xE4DF46D500000000ull;
    const std::uint64_t args[]{actor.lo, actor.hi, 0, 0, item, default_amount, default_reason, 1, 0};
    const auto* api = shvi::api();
    std::uint64_t task = 0, pin = 0;
    if (api->script_native_task(shvi::sdk::EngineHash("VI_GIVE_ITEM_TO_PED_ASYNC"), task_type,
        args, std::size(args), &task) != SHVI_OK || !task ||
        api->script_object_pin(task, &pin) != SHVI_OK || !pin) return;
    const auto until = GetTickCount64() + 1500;
    do {
        std::int32_t done = 0;
        if (api->script_task_is_completed(task, &done) == SHVI_OK && done) {
            api->script_object_unpin(pin);
            return;
        }
        shvi::wait(0);
    } while (GetTickCount64() < until);
    // The SDK requires that a task which may still run remain pinned.
    api->log("coop profile: a P2 weapon grant is still pending");
}

N::Vec3 vec(Point point) { return {point.x, point.y, point.z}; }
}

bool RegisterProfileApi(HMODULE module) {
    open_profile = reinterpret_cast<Open>(GetProcAddress(module, "coop_splitscreen_vodka_open_profile_v1"));
    save_profile = reinterpret_cast<Save>(GetProcAddress(module, "coop_splitscreen_vodka_save_profile_v1"));
    abandon_profile = reinterpret_cast<Abandon>(GetProcAddress(module, "coop_splitscreen_vodka_abandon_profile_v1"));
    return open_profile && save_profile && abandon_profile;
}

bool ProfileNativesAvailable(const shvi_api* api) {
    if (!SHVI_API_HAS(api, script_native_task) || !SHVI_API_HAS(api, script_object_pin) ||
        !SHVI_API_HAS(api, script_object_unpin) || !SHVI_API_HAS(api, script_task_is_completed)) return false;
    for (const auto* native : {"GET_PED_MONEY", "SET_PED_MONEY", "HAS_PED_GOT_WEAPON",
        "SET_CURRENT_PED_WEAPON", "VI_GIVE_ITEM_TO_PED_ASYNC", "GET_PED_AMMO_TYPE_FROM_WEAPON",
        "GET_PED_AMMO_BY_TYPE", "SET_PED_AMMO_BY_TYPE", "GET_PED_RELATIONSHIP_GROUP_HASH",
        "SET_ENTITY_CAN_BE_DAMAGED", "SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP",
        "SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER", "SHOOT_SINGLE_BULLET_BETWEEN_COORDS"}) {
        if (!api->native_exists(shvi::sdk::EngineHash(native))) return false;
    }
    return true;
}

bool PlayerProfile::open(std::uint16_t slot, std::uint16_t appearance) {
    if (slot > 10000 || appearance > looks.size() || !open_profile(slot, &state_, sizeof(state_))) return false;
    bound_ = true;
    if (appearance) state_.appearance = appearance - 1;
    return true;
}

std::uint64_t PlayerProfile::model() const { return looks[state_.appearance]; }

void PlayerProfile::apply(shvi_entity_ref actor, shvi_entity_ref protagonist) {
    // Only the separate ped gets a wallet and damage settings. P1 retains
    // the Story Mode inventory, relationship group and native protections.
    N::PED::SET_PED_MONEY(actor, static_cast<std::int32_t>(state_.money));
    N::ENTITY::SET_ENTITY_CAN_BE_DAMAGED(actor, true);
    N::ENTITY::SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP(actor, true,
        N::PED::GET_PED_RELATIONSHIP_GROUP_HASH(protagonist));
    N::PED::SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER(actor, 1.0f);
    for (unsigned index = 0; index < arsenal.size(); ++index) {
        if ((state_.weapons & (1u << index)) && !has_weapon(actor, index)) grant_weapon(actor, arsenal[index]);
        equipped_[index] = has_weapon(actor, index);
        if (equipped_[index]) {
            const auto ammo_type = N::WEAPON::GET_PED_AMMO_TYPE_FROM_WEAPON(actor, arsenal[index]);
            if (ammo_type) N::WEAPON::SET_PED_AMMO_BY_TYPE(actor, ammo_type, static_cast<int>(state_.ammo[index]), 0);
        }
    }
    if (equipped_[state_.selected]) equip(actor, state_.selected);
    applied_ = true;
}

unsigned PlayerProfile::choose_weapon(shvi_entity_ref actor, bool wheel, float horizontal, bool quick_switch) {
    const auto select = [&](unsigned slot) {
        if (!equipped_[slot] || slot == state_.selected) return;
        state_.selected = slot;
        equip(actor, slot);
    };
    if (wheel) {
        if (!wheel_open_) wheel_selection_ = state_.selected;
        if (std::abs(horizontal) > 0.23f) {
            const unsigned desired = horizontal > 0;
            if (equipped_[desired]) wheel_selection_ = desired;
        }
    } else if (wheel_open_) {
        select(wheel_selection_);
    } else if (quick_switch && !switch_held_) {
        select(1 - state_.selected);
    }
    switch_held_ = quick_switch;
    wheel_open_ = wheel;
    return wheel ? 8u | (wheel_selection_ << 2) | unsigned(equipped_[0]) | (unsigned(equipped_[1]) << 1) : 0u;
}

void PlayerProfile::update(shvi_entity_ref actor, Point origin, const ViewPose& view, bool fire, std::uint64_t now) {
    if (now >= next_save_) {
        next_save_ = now + 1800;
        save(actor, false);
    }
    if (!fire || !equipped_[state_.selected] || !state_.ammo[state_.selected] || now - last_shot_ < 250) return;

    const auto muzzle = origin + Point{0, 0, 0.65f} + view.forward * 0.9f + view.right * 0.35f;
    N::MISC::SHOOT_SINGLE_BULLET_BETWEEN_COORDS(vec(muzzle), vec(view.eye + view.forward * 95.0f),
        22, true, arsenal[state_.selected], actor, false, -1.0f, false);
    --state_.ammo[state_.selected];
    last_shot_ = now;
    if (!state_.ammo[state_.selected]) save(actor, false);
}

void PlayerProfile::save(shvi_entity_ref actor, bool close) {
    if (!bound_) return;
    if (!applied_) {
        if (close) abandon();
        return;
    }
    if ((actor.lo || actor.hi) && N::ENTITY::DOES_ENTITY_EXIST(actor)) {
        state_.money = std::min(N::PED::GET_PED_MONEY(actor), 0x7fffffffu);
        for (unsigned index = 0; index < arsenal.size(); ++index) {
            if (!equipped_[index] && has_weapon(actor, index)) {
                equipped_[index] = true;
                state_.weapons |= 1u << index;
                const auto type = N::WEAPON::GET_PED_AMMO_TYPE_FROM_WEAPON(actor, arsenal[index]);
                if (type) state_.ammo[index] = std::clamp(N::WEAPON::GET_PED_AMMO_BY_TYPE(actor, type), 0, 999);
            }
        }
    }
    const bool success = save_profile(&state_, sizeof(state_), int(close)) != 0;
    if (!success && !save_error_) shvi::api()->log("coop profile: P2 progress could not be written");
    save_error_ = !success;
    if (close) {
        if (!success) abandon_profile();
        *this = {};
    }
}

void PlayerProfile::abandon() {
    if (bound_) abandon_profile();
    *this = {};
}
}
