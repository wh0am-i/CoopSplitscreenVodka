// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <atomic>
#include <cstdint>
#include <shvi/shvi.h>

namespace coop {
// Zero suspends capture. The low bit selects P1/P2; the remaining bits
// identify an individual camera request within a running session.
inline std::atomic<std::uint64_t> confirmed{}, captured{};
inline std::atomic<std::uint64_t> session{};
inline std::atomic<bool> display{};
inline std::atomic<bool> composed{};
inline std::atomic<std::uint64_t> heartbeat{};

void Present(const shvi_present_info*, void*);
}
