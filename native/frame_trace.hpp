// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "diagnostic_mode.hpp"
#include "dual_view.hpp"
#include <array>

namespace coop {
// Set once before registering callbacks.
inline DiagnosticMode experiment{DiagnosticMode::Off};
struct ViewObservation {
    std::uint64_t ticket{};
    Point eye{}, forward{};
    float scene_fov{};
    unsigned passes{};
};
struct PresentObservation {
    std::uint64_t generation{}, present{}, observed_ticket{};
    std::array<PresentationSample, 2> copies{};
    unsigned width{}, height{}, format{};
    bool composed{};
};
void ObserveView(const ViewObservation& sample);
void ObservePresent(const PresentObservation& sample);
void ObserveReset(bool incoming, bool injected);
void LogFrameObservations(std::uint64_t now);
}
