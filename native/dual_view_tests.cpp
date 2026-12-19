// SPDX-License-Identifier: GPL-3.0-or-later
#include "dual_view.hpp"
#include "viewport_camera.hpp"

static_assert(!coop::uses_viewport(coop::DiagnosticMode::Duplicate));
static_assert(coop::draws_split(coop::DiagnosticMode::Duplicate));
static_assert(coop::uses_viewport(coop::DiagnosticMode::SameReset));
static_assert(coop::diagnostic_pose(coop::DiagnosticMode::SameReset) == coop::PoseChange::None);
static_assert(coop::diagnostic_pose(coop::DiagnosticMode::Offset) ==
              coop::diagnostic_pose(coop::DiagnosticMode::OffsetSplit));
static_assert(!coop::draws_split(coop::DiagnosticMode::Offset));

int main() {
    const coop::PresentationSample copy{9, 42, 100};
    if (copy.belongs_to(8) || !copy.belongs_to(9) || coop::PresentationSample{}.belongs_to(0)) return 20;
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

    coop::ViewDeadline deadline;
    deadline.begin(100, 10);
    // A multi-second render hitch has not yet used the camera's frame budget.
    if (deadline.expired(2690, 13) || deadline.expired(1000, 50)) return 6;
    if (!deadline.expired(1150, 34) || !deadline.expired(4600, 10)) return 7;
    deadline.begin(4600, 100);
    if (deadline.expired(4601, 101)) return 8;

    const auto pose = coop::orbit_pose(orbit, p2);
    if (coop::distance_squared(pose.eye, orbit.eye(p2) + pose.right * 0.32f) > 0.001f ||
        coop::distance_squared(pose.eye + pose.forward * coop::Orbit::radius, p2 + pose.right * 0.32f) > 0.001f) return 9;
    const auto aimed = coop::orbit_pose(orbit, p2, true);
    if (coop::distance_squared(aimed.eye, pose.eye) < 0.2f ||
        coop::distance_squared(aimed.forward, pose.forward) > 0.001f) return 10;
    const auto tall = coop::shoulder_focus(p2, p2 + coop::Point{0, 0, 1.75f});
    const auto short_ped = coop::shoulder_focus(p2, p2 + coop::Point{0, 0, 1.50f});
    const auto fallback = coop::shoulder_focus(p2, {});
    if (std::abs((tall.z - short_ped.z) - 0.25f) > 0.001f ||
        std::abs((fallback.z - p2.z) - 0.65f) > 0.001f) return 11;
    using coop::RenderView;
    if (coop::history_cut(RenderView::Story, RenderView::P1) ||
        !coop::history_cut(RenderView::P1, RenderView::P2) ||
        coop::history_cut(RenderView::P2, RenderView::P2) ||
        !coop::history_cut(RenderView::P2, RenderView::P1) ||
        !coop::history_cut(RenderView::P2, RenderView::Story)) return 12;
    return 0;
}
