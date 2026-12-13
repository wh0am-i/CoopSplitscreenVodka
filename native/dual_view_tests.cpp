// SPDX-License-Identifier: GPL-3.0-or-later
#include "dual_view.hpp"

int main() {
    const auto top = coop::horizontal(1081, 0);
    const auto bottom = coop::horizontal(1081, 1);
    if (top.top != 0 || top.height != 540 || bottom.top != 540 || bottom.height != 541) return 1;

    coop::Orbit orbit;
    const coop::Point p2{40, 50, 12};
    const auto before = orbit.eye(p2);
    orbit.look(1.0f, 0.25f, 0.5f);
    if (coop::distance_squared(before, orbit.eye(p2)) < 1) return 2;
    if (coop::distance_squared(orbit.eye(p2), orbit.eye(p2 + coop::Point{10, 0, 0})) < 99) return 3;

    coop::CaptureGate gate;
    if (gate.ready(4) || !gate.ready(4)) return 4;
    gate.captured();
    if (gate.ready(4) || gate.ready(5) || gate.ready(0) || gate.ready(5) || !gate.ready(5)) return 5;
    return 0;
}
