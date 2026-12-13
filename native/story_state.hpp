// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <atomic>
#include <array>
#include <cstdint>
#include <shvi/shvi.h>

namespace coop {
// Zero suspends capture. The low bit selects P1/P2; the remaining bits
// identify an individual camera request within a running session.
inline std::atomic<std::uint64_t> confirmed{}, captured{};
inline std::atomic<std::uint64_t> session{};
inline std::atomic<bool> display{};
inline std::atomic<bool> composed{};
inline std::atomic<bool> p2_aiming{};
inline std::atomic<std::uint64_t> heartbeat{};
inline std::atomic<std::uint64_t> presents{};
inline std::atomic<unsigned> viewport_passes{};

struct MenuFrame {
    std::uint32_t revision, selected;
    std::array<std::array<char, 80>, 7> lines;
};
static_assert(sizeof(MenuFrame) == 568);

using ReadMenu = int (*)(MenuFrame*, std::uint32_t);
inline ReadMenu read_menu{};
inline void (*poll_menu_key)(){};
void Present(const shvi_present_info*, void*);
}
