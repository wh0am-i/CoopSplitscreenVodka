// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "story_state.hpp"

#include <windows.h>
#include <cstdint>
#include <vector>

namespace coop {
inline constexpr unsigned menu_width = 512;
inline constexpr unsigned menu_height = 334;

// GDI rasterizes text into memory. The menu is then uploaded and drawn by
// the in-game D3D12 callback, with no menu HWND or desktop compositing.
std::vector<std::uint32_t> MenuBitmap(const MenuFrame&);
}
