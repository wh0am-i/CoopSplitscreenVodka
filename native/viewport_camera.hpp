// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "dual_view.hpp"
#include <cstddef>

namespace coop {
struct ViewPose {
    Point eye, right, forward, up;
};

inline ViewPose orbit_pose(const Orbit& orbit, Point feet, bool aiming = false) {
    const auto right = orbit.right();
    const auto horizontal = orbit.forward();
    const auto forward = horizontal * std::cos(orbit.pitch) + Point{0, 0, -std::sin(orbit.pitch)};
    const auto up = horizontal * std::sin(orbit.pitch) + Point{0, 0, std::cos(orbit.pitch)};
    auto eye = orbit.eye(feet);
    if (aiming) eye = eye + right * 0.8f + Point{0, 0, 0.2f};
    return {eye, right, forward, up};
}

bool InstallViewport(const std::uint8_t* image, std::size_t size);
void RequestViewport(std::uint64_t ticket, const ViewPose& pose = {});
}
