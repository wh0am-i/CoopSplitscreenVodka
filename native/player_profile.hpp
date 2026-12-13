// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "dual_view.hpp"

#include <windows.h>
#include <shvi/shvi.h>
#include <array>

namespace coop {
bool RegisterProfileApi(HMODULE module);
bool ProfileNativesAvailable(const shvi_api* api);

class PlayerProfile {
public:
    bool open(std::uint16_t slot, std::uint16_t appearance);
    std::uint64_t model() const;
    void apply(shvi_entity_ref actor, shvi_entity_ref protagonist);
    void update(shvi_entity_ref actor, Point feet, const Orbit& orbit,
                bool aim, bool fire, bool switch_weapon, std::uint64_t now);
    void save(shvi_entity_ref actor, bool close);
    void abandon();

private:
    struct State {
        std::uint32_t money, appearance, weapons, selected;
        std::array<std::uint32_t, 2> ammo;
    };
    static_assert(sizeof(State) == 24);
    State state_{};
    bool bound_{}, applied_{}, switch_held_{}, save_error_{};
    std::uint64_t last_shot_{}, next_save_{};
    std::array<bool, 2> equipped_{};
};
}
