// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <array>
#include <cstdint>
#include <shvi/shvi.h>

namespace coop {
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
constexpr std::uint16_t test_p2_on_story = 0x5032;

bool ProbeNativesAvailable(const shvi_api* api);
bool SameActor(shvi_entity_ref a, shvi_entity_ref b);
shvi_entity_ref OtherProtagonist();

class PlayerProbe {
public:
    void sample(const InputFrame& frame, bool fresh, bool menu, shvi_entity_ref primary,
                shvi_entity_ref temporary, std::uint64_t now);
private:
    std::uint64_t next_report_{}, next_transition_{};
    unsigned previous_flags_{};
    bool initialized_{};
};
}
