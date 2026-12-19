// SPDX-License-Identifier: GPL-3.0-or-later
#include "frame_trace.hpp"
#include "story_state.hpp"

#include <windows.h>
#include <shvi/shvi.hpp>
#include <cstdio>

namespace coop {
namespace {
SRWLOCK view_lock = SRWLOCK_INIT, present_lock = SRWLOCK_INIT;
std::array<ViewObservation, 2> views{};
PresentObservation presentation{};
std::atomic<unsigned> lost{}, dispatches{}, incoming_resets{}, injected_resets{};
}

void ObserveView(const ViewObservation& sample) {
    if (!TryAcquireSRWLockExclusive(&view_lock)) { ++lost; return; }
    views[sample.ticket & 1] = sample;
    ReleaseSRWLockExclusive(&view_lock);
}

void ObservePresent(const PresentObservation& sample) {
    if (!TryAcquireSRWLockExclusive(&present_lock)) { ++lost; return; }
    presentation = sample;
    ReleaseSRWLockExclusive(&present_lock);
}

void ObserveReset(bool incoming, bool injected) {
    ++dispatches;
    if (incoming) ++incoming_resets;
    if (injected) ++injected_resets;
}

void LogFrameObservations(std::uint64_t now) {
    std::array<ViewObservation, 2> last_views;
    AcquireSRWLockShared(&view_lock);
    last_views = views;
    ReleaseSRWLockShared(&view_lock);
    AcquireSRWLockShared(&present_lock);
    const auto last_present = presentation;
    ReleaseSRWLockShared(&present_lock);
    const auto age = [&](const PresentationSample& sample) -> long long {
        return sample.belongs_to(last_present.generation) && now >= sample.at_ms
            ? static_cast<long long>(now - sample.at_ms) : -1;
    };
    char line[520];
    std::snprintf(line, sizeof(line),
        "coop-diag render generation=%llu present=%llu size=%ux%u format=%u observed_ticket=%llu "
        "composed=%d copy_presents=%llu/%llu copy_age_ms=%lld/%lld world_tick=unknown gpu_submission=unknown "
        "dispatch_probe=%d dispatches=%u resets_in=%u resets_injected=%u effective_backend_reset=unknown dropped=%u",
        last_present.generation, last_present.present, last_present.width, last_present.height,
        last_present.format, last_present.observed_ticket, int(last_present.composed),
        last_present.copies[0].present, last_present.copies[1].present, age(last_present.copies[0]),
        age(last_present.copies[1]), int(experiment == DiagnosticMode::SameReset),
        dispatches.exchange(0), incoming_resets.exchange(0),
        injected_resets.exchange(0), lost.exchange(0));
    shvi::api()->log(line);
    for (const auto& v : last_views) {
        if (!v.ticket) continue;
        std::snprintf(line, sizeof(line),
            "coop-diag viewport ticket=%llu passes=%u published_eye=%.2f,%.2f,%.2f "
            "published_forward=%.3f,%.3f,%.3f scene_fov=%.2f",
            v.ticket, v.passes, v.eye.x, v.eye.y, v.eye.z,
            v.forward.x, v.forward.y, v.forward.z, v.scene_fov);
        shvi::api()->log(line);
    }
}
}
