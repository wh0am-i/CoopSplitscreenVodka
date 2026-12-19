// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "dual_view.hpp"
#include "diagnostic_mode.hpp"
#include <cstddef>

namespace coop {
struct ViewPose {
    Point eye, right, forward, up;
};

inline ViewPose orbit_pose(const Orbit& orbit, Point focus, bool aiming = false) {
    const auto right = orbit.right();
    const auto horizontal = orbit.forward();
    const auto forward = horizontal * std::cos(orbit.pitch) + Point{0, 0, -std::sin(orbit.pitch)};
    const auto up = horizontal * std::sin(orbit.pitch) + Point{0, 0, std::cos(orbit.pitch)};
    auto eye = orbit.eye(focus) + right * (aiming ? 0.78f : 0.32f);
    return {eye, right, forward, up};
}

bool InstallViewport(const std::uint8_t* image, std::size_t size);
bool InstallTemporalReset();
void RequestViewport(std::uint64_t ticket, const ViewPose& pose = {}, PoseChange change = PoseChange::Replace);
}
