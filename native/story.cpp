// SPDX-License-Identifier: GPL-3.0-or-later
#include "dual_view.hpp"
#include "player_profile.hpp"
#include "story_state.hpp"
#include "viewport_camera.hpp"

#include <windows.h>
#include <shvi/natives_full.hpp>
#include <shvi/shvi.hpp>

#include <array>
#include <cstdio>

namespace {
namespace N = shvi::nativedb;
using N::Vec3;

// The Rust module publishes input and accepts one result for each menu request.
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
using ReadInputs = int (*)(InputFrame*, std::uint32_t);
using ReportStatus = void (*)(std::uint16_t, std::uint16_t);
using ToggleMenu = void (*)();

enum class Status : std::uint16_t {
    Idle = 1, Adding, Preparing, Split, Removing, NeedStory,
    DeviceLost, SpawnFailed, CameraFailed, LeftStory, Paused, Recovering, ProfileFailed, ViewUnavailable,
};

constexpr auto kBuild = 1794606036u;
ReadInputs read_inputs{};
ReportStatus report_status{};
ToggleMenu toggle_menu{};
std::atomic<bool> event_key_held{};
std::atomic<std::uint64_t> last_menu_press{};
const std::uint8_t* game_image{};
std::atomic<bool> viewport_ready{};

coop::Point point(Vec3 v) { return {v.x, v.y, v.z}; }
Vec3 vec(coop::Point p) { return {p.x, p.y, p.z}; }
bool finite(coop::Point p) { return std::isfinite(p.x) && std::isfinite(p.y) && std::isfinite(p.z); }
bool present(shvi_entity_ref ped) { return (ped.lo || ped.hi) && N::ENTITY::DOES_ENTITY_EXIST(ped); }

void log(const char* text) { shvi::api()->log(text); }
enum class Scene { Gameplay, Pause, Frontend };

Scene scene() {
    // Same read-only Story Mode gates as VODKA v0.7.0. The DLL is accepted
    // only for this known game image before these bytes are read.
    const auto* state = static_cast<const volatile std::uint8_t*>(game_image);
    if (state[0x09848c01]) return Scene::Frontend;
    if (state[0x0abbe2e0] || state[0x0abbe2e1] || state[0x07446278]) return Scene::Pause;
    return Scene::Gameplay;
}

bool find_input_module() {
    wchar_t path[32768];
    const DWORD count = GetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", path, DWORD(std::size(path)));
    if (count == 0 || count >= std::size(path)) return false;
    const HMODULE module = GetModuleHandleW(path);
    if (!module) return false;
    read_inputs = reinterpret_cast<ReadInputs>(GetProcAddress(module, "coop_splitscreen_vodka_read_inputs_v1"));
    report_status = reinterpret_cast<ReportStatus>(GetProcAddress(module, "coop_splitscreen_vodka_report_story_v1"));
    coop::read_menu = reinterpret_cast<coop::ReadMenu>(GetProcAddress(module, "coop_splitscreen_vodka_read_menu_v1"));
    toggle_menu = reinterpret_cast<ToggleMenu>(GetProcAddress(module, "coop_splitscreen_vodka_toggle_menu_v1"));
    return read_inputs && report_status && coop::read_menu && toggle_menu && coop::RegisterProfileApi(module);
}

void menu_press() {
    const auto now = GetTickCount64();
    auto last = last_menu_press.load();
    // The window event and the present-time poll can see the same press.
    if (now < last || now - last < 150 || !last_menu_press.compare_exchange_strong(last, now)) return;
    toggle_menu();
    log("split: F8 received by game module");
}

void on_key(std::uint32_t vk, int down, void*) {
    if (vk == VK_F8 && !event_key_held.exchange(down != 0) && down) menu_press();
}

class PlayerTwo {
public:
    bool active() const { return actor_.lo || actor_.hi; }
    Status status() const {
        if (status_ == Status::Preparing && coop::composed.load()) return Status::Split;
        return status_;
    }

    void start(std::uint16_t slot, std::uint16_t appearance) {
        const auto p1 = N::PLAYER::PLAYER_PED_ID();
        if (scene() != Scene::Gameplay || !present(p1) || !N::CAM::IS_GAMEPLAY_CAM_RENDERING()) {
            log("split: enter free-roam gameplay before adding P2");
            status_ = Status::NeedStory;
            return;
        }
        const auto position = point(N::ENTITY::GET_ENTITY_COORDS(p1, true));
        const auto forward = point(N::ENTITY::GET_ENTITY_FORWARD_VECTOR(p1));
        const auto heading = N::ENTITY::GET_ENTITY_HEADING(p1);
        const auto spawn = position + coop::Point{forward.y, -forward.x, 0} * 2.5f;
        if (!finite(spawn) || !std::isfinite(heading)) { status_ = Status::SpawnFailed; return; }
        if (!profile_.open(slot, appearance)) {
            log("split: could not open the independent P2 profile for the selected story slot");
            status_ = Status::ProfileFailed;
            return;
        }
        const int result = shvi::api()->ped_create(profile_.model(), spawn.x, spawn.y, spawn.z, heading, 7000, &actor_);
        if (result != SHVI_OK || !present(actor_) || (actor_.lo == p1.lo && actor_.hi == p1.hi)) {
            actor_ = {};
            profile_.abandon();
            char reason[96];
            std::snprintf(reason, sizeof(reason), "split: P2 creation failed (SDK status %d)", result);
            log(reason);
            status_ = Status::SpawnFailed;
            return;
        }
        log("split: new P2 character created");
        if (scene() != Scene::Gameplay) { stop(Status::LeftStory); return; }
        N::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(actor_, true);
        profile_.apply(actor_, p1);
        if (scene() != Scene::Gameplay) { stop(Status::LeftStory); return; }
        orbit_ = {};
        orbit_.yaw = std::atan2(-forward.x, forward.y);
        last_tick_ = GetTickCount64();
        last_task_ = 0;
        retry_at_ = 0;
        recovery_attempts_ = 0;
        action_until_ = 0;
        p1_wheel_until_ = 0;
        jump_held_ = vehicle_held_ = false;
        if (viewport_ready.load()) {
            static const bool temporal = coop::InstallTemporalReset();
            (void)temporal;
            begin_views(last_tick_);
            log("split: P2 orbit camera ready");
        } else {
            status_ = Status::ViewUnavailable;
            log("split: P2 active in single view because viewport integration is unavailable");
        }
    }

    void stop(Status result) {
        result_ = result;
        restore_view();
        if (!active()) { status_ = result_; return; }
        const auto until = GetTickCount64() + 2000;
        while (shvi::api()->script_owner_tick() != SHVI_OK && GetTickCount64() < until) shvi::wait(0);
        if (shvi::api()->script_owner_tick() == SHVI_OK) {
            profile_.save(actor_, true);
            if (present(actor_)) N::PED::DELETE_PED(shvi_p2u(&actor_));
        } else {
            log("split: cleanup will be retried when the game assigns a script owner");
            cleanup_pending_ = true;
            status_ = Status::Removing;
            return;
        }
        actor_ = {};
        moving_ = false;
        cleanup_pending_ = false;
        status_ = result_;
    }

    void update() {
        if (cleanup_pending_) {
            if (shvi::api()->script_owner_tick() == SHVI_OK) stop(result_);
            return;
        }
        if (!active()) return;
        const auto current_scene = scene();
        if (current_scene == Scene::Pause) {
            if (status_ != Status::Paused) {
                restore_view();
                pause_movement();
                status_ = Status::Paused;
            }
            return;
        }
        const auto protagonist = N::PLAYER::PLAYER_PED_ID();
        if (current_scene != Scene::Gameplay || !present(protagonist) ||
            !present(actor_) || N::PED::IS_PED_DEAD_OR_DYING(actor_, false)) {
            stop(Status::LeftStory);
            return;
        }
        const auto now = GetTickCount64();
        coop::heartbeat.store(now);
        const auto dt = std::min(0.1f, static_cast<float>(now - last_tick_) * 0.001f);
        last_tick_ = now;
        InputFrame frame{};
        if (read_inputs(&frame, sizeof(frame)) == 0 || !frame.focused) {
            frame = {};
        }
        if (frame.players[0].buttons & 0x0100) p1_wheel_until_ = now + 300;
        const bool p1_wheel = now < p1_wheel_until_;
        coop::p1_weapon_wheel.store(p1_wheel);
        const auto& input = frame.players[1];
        const auto feet = point(N::ENTITY::GET_ENTITY_COORDS(actor_, true));
        if (!finite(feet)) {
            if (status_ != Status::Recovering) recover_view(now, "P2 position unavailable");
            return;
        }
        const auto horizontal = coop::stick(input.right_x);
        const bool keyboard = input.slot == 5;
        const bool seated = N::PED::IS_PED_IN_ANY_VEHICLE(actor_, false, false, false);
        const bool p2_wheel = !seated && (input.buttons & (keyboard ? 0x0020 : 0x0100));
        if (!input.connected) profile_.cancel_wheel();
        const bool wheel_was_open = coop::p2_weapon_wheel.load() != 0;
        coop::p2_weapon_wheel.store(profile_.choose_weapon(actor_, p2_wheel, horizontal,
            keyboard && (input.buttons & 0x8000)));
        if (!p2_wheel && !wheel_was_open) orbit_.look(horizontal, coop::stick(input.right_y), dt);
        const bool aiming = !seated && !p2_wheel && input.left_trigger > 30;
        coop::p2_aiming.store(aiming);
        if (p2_wheel) pause_movement();
        else if (!action(input, feet, seated, now)) walk(input, feet, now);
        const auto head = point(N::PED::GET_PED_BONE_COORDS(actor_, 31086, {})); // SKEL_Head
        const auto pose = coop::orbit_pose(orbit_, coop::shoulder_focus(feet, head), aiming);
        const bool can_fire = !seated && !p2_wheel && !wheel_was_open && now >= action_until_;
        profile_.update(actor_, feet, pose, can_fire && input.right_trigger > 30, now);
        update_radar(protagonist, feet);

        if (!viewport_ready.load()) {
            status_ = Status::ViewUnavailable;
            return;
        }
        if (!N::CAM::IS_GAMEPLAY_CAM_RENDERING()) {
            if (coop::display.load()) recover_view(now, "gameplay viewport temporarily unavailable");
            return;
        }
        if (status_ == Status::Paused || status_ == Status::Recovering) {
            if (now < retry_at_) return;
            begin_views(now);
        }

        if ((ticket_ & 1) && p1_wheel) {
            next_ticket(now, false);
            return;
        }
        if (coop::captured.load() == ticket_) {
            if (recovery_attempts_ && ++stable_captures_ == 8) {
                recovery_attempts_ = 0;
                log("split: both views recovered with P2 still present");
            }
            const bool p2 = !p1_wheel && !(ticket_ & 1);
            next_ticket(now, p2, p2 ? pose : coop::ViewPose{});
            return;
        }
        const auto frames = coop::presents.load(std::memory_order_relaxed);
        if (deadline_.expired(now, frames)) {
            char reason[128];
            std::snprintf(reason, sizeof(reason), "%s viewport timeout after %llu presents (scene/frustum/view=%u, ack=%d)",
                ticket_ & 1 ? "P2" : "P1", static_cast<unsigned long long>(deadline_.frames(frames)),
                coop::viewport_passes.load(std::memory_order_relaxed),
                int(coop::confirmed.load() == ticket_));
            recover_view(now, reason);
        }
    }

    bool pending() const { return cleanup_pending_; }
    void reject_device() { status_ = Status::DeviceLost; }

private:
    void restore_view() {
        coop::display.store(false);
        coop::composed.store(false);
        coop::p2_aiming.store(false);
        coop::p1_weapon_wheel.store(false);
        coop::p2_weapon_wheel.store(0);
        profile_.cancel_wheel();
        coop::RequestViewport(0);
    }

    void pause_movement() {
        if (moving_ && present(actor_)) N::TASK::TASK_STAND_STILL(actor_, 250);
        moving_ = false;
    }

    void recover_view(std::uint64_t now, const char* reason) {
        char message[248];
        std::snprintf(message, sizeof(message), "split: %s; restoring P1 and retrying with P2 retained", reason);
        log(message);
        restore_view();
        pause_movement();
        status_ = Status::Recovering;
        retry_at_ = now + (450u << std::min(recovery_attempts_, 3u));
        recovery_attempts_ = std::min(recovery_attempts_ + 1, 4u);
    }

    void update_radar(shvi_entity_ref protagonist, coop::Point feet) {
        const auto relative = point(N::ENTITY::GET_ENTITY_COORDS(protagonist, true)) + feet * -1.0f;
        if (!finite(relative)) { coop::p2_radar.store(0); return; }
        const auto right = orbit_.right(), forward = orbit_.forward();
        const auto scale = 115.0f / std::max(50.0f, std::hypot(relative.x, relative.y));
        const int x = 128 + static_cast<int>((relative.x * right.x + relative.y * right.y) * scale);
        const int y = 128 - static_cast<int>((relative.x * forward.x + relative.y * forward.y) * scale);
        coop::p2_radar.store(0x10000u | (unsigned(y) << 8) | unsigned(x));
    }

    void begin_views(std::uint64_t now) {
        stable_captures_ = 0;
        next_ticket(now, false);
        status_ = Status::Preparing;
        coop::composed.store(false);
        coop::session.fetch_add(1);
        coop::display.store(true);
    }

    void next_ticket(std::uint64_t now, bool second, const coop::ViewPose& pose = {}) {
        ticket_ = (++generation_ << 1) | std::uint64_t(second);
        deadline_.begin(now, coop::presents.load(std::memory_order_relaxed));
        coop::RequestViewport(ticket_, pose);
    }

    bool enter_nearby_vehicle(coop::Point feet) {
        std::array<shvi_entity_ref, 512> vehicles{};
        const int count = std::clamp(shvi::api()->world_get_all(SHVI_ENTITY_VEHICLE, vehicles.data(),
            static_cast<int>(vehicles.size())), 0, static_cast<int>(vehicles.size()));
        float closest = 7.0f * 7.0f;
        shvi_entity_ref target{};
        int seat = -1;
        for (int index = 0; index < count; ++index) {
            const auto vehicle = vehicles[index];
            if (!present(vehicle)) continue;
            const float distance = coop::distance_squared(point(N::ENTITY::GET_ENTITY_COORDS(vehicle, true)), feet);
            if (!(distance < closest) || !N::VEHICLE::IS_VEHICLE_DRIVEABLE(vehicle, true, false)) continue;
            const int passengers = std::clamp(N::VEHICLE::GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS(vehicle), 0, 8);
            for (int candidate = -1; candidate < passengers; ++candidate) {
                if (N::VEHICLE::IS_VEHICLE_SEAT_FREE(vehicle, candidate)) {
                    seat = candidate;
                    target = vehicle;
                    closest = distance;
                    break;
                }
            }
        }
        if (!(target.lo || target.hi)) return false;
        N::TASK::TASK_ENTER_VEHICLE(actor_, target, 5000, seat, 2.0f, 1);
        return true;
    }

    bool action(PlayerInput input, coop::Point feet, bool seated, std::uint64_t now) {
        const bool keyboard = input.slot == 5;
        const bool vehicle = (input.buttons & (keyboard ? 0x0200 : 0x8000)) != 0;
        const bool jump = (input.buttons & 0x1000) != 0;
        const bool enter_or_exit = vehicle && !vehicle_held_;
        const bool do_jump = jump && !jump_held_;
        vehicle_held_ = vehicle;
        jump_held_ = jump;

        if (enter_or_exit && seated) {
            const auto current = N::PED::GET_VEHICLE_PED_IS_USING(actor_, false);
            if (present(current)) {
                N::TASK::TASK_LEAVE_VEHICLE(actor_, current, 0, {}, 0, 0);
                action_until_ = now + 1000;
            }
            moving_ = false;
            return true;
        }
        if (seated || now < action_until_ || N::PED::IS_PED_JUMPING(actor_) ||
            N::PED::IS_PED_FALLING(actor_)) return true;
        if (enter_or_exit && enter_nearby_vehicle(feet)) {
            action_until_ = now + 5000;
            moving_ = false;
            return true;
        }
        if (do_jump) {
            N::TASK::TASK_JUMP(actor_, false);
            action_until_ = now + 500;
            moving_ = false;
            return true;
        }
        return false;
    }

    void walk(PlayerInput input, coop::Point feet, std::uint64_t now) {
        const float x = coop::stick(input.left_x), y = coop::stick(input.left_y);
        const float amount = std::hypot(x, y);
        if (amount < 0.04f) {
            if (moving_) N::TASK::TASK_STAND_STILL(actor_, 250);
            moving_ = false;
            return;
        }
        if (moving_ && now - last_task_ < 95) return;
        const float pace = (input.buttons & 0x0040) ? 2.8f : std::max(0.8f, std::min(1.0f, amount) * 1.9f);
        const auto direction = (orbit_.right() * x + orbit_.forward() * y) * (1.0f / amount);
        N::TASK::TASK_GO_TO_COORD_ANY_MEANS(actor_, vec(feet + direction * 2.75f), pace, {}, false, 0, 0.0f);
        last_task_ = now;
        moving_ = true;
    }

    shvi_entity_ref actor_{};
    std::uint64_t ticket_{}, generation_{}, last_tick_{}, last_task_{}, retry_at_{};
    std::uint64_t action_until_{}, p1_wheel_until_{};
    unsigned recovery_attempts_{}, stable_captures_{};
    bool moving_{}, cleanup_pending_{}, jump_held_{}, vehicle_held_{};
    Status status_{Status::Idle}, result_{Status::Idle};
    coop::Orbit orbit_{};
    coop::PlayerProfile profile_{};
    coop::ViewDeadline deadline_{};
};

void script(void*) {
    PlayerTwo p2;
    std::uint16_t last_command = 0;
    log("split: use the F8 co-op menu to add or remove P2 in free roam");
    const auto publish = [](std::uint16_t token, Status state) {
        report_status(token, static_cast<std::uint16_t>(state));
    };
    publish(0, Status::Idle);
    for (;;) {
        shvi::wait(0);
        InputFrame frame{};
        if (read_inputs(&frame, sizeof(frame)) != 0 && frame.focused) {
            const auto token = frame.players[1].reserved;
            if ((token >> 1) != 0 && token != last_command) {
                last_command = token;
                if ((token & 1) == 0) {
                    publish(token, Status::Removing);
                    p2.stop(Status::Idle);
                } else if (!p2.active() && !p2.pending()) {
                    const auto& p1 = frame.players[0];
                    const auto& p2_input = frame.players[1];
                    if (p1.slot && p2_input.slot && p1.slot != p2_input.slot &&
                        p1.connected && p2_input.connected) {
                        publish(token, Status::Adding);
                        p2.start(frame.players[2].reserved, frame.players[3].reserved);
                    } else {
                        p2.reject_device();
                    }
                }
            }
        }
        p2.update();
        publish(last_command, p2.status());
    }
}
void poll_menu_input() {
    static bool was_down = false;
    DWORD pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &pid);
    const bool down = pid == GetCurrentProcessId() && GetAsyncKeyState(VK_F8) < 0;
    if (down && !was_down) menu_press();
    was_down = down;
}
}

extern "C" SHVI_PLUGIN_EXPORT int shvi_plugin_load(const shvi_api* api) {
    if (!shvi_api_compatible(api) || !SHVI_API_HAS(api, game_image) ||
        !SHVI_API_HAS(api, ped_create) || !SHVI_API_HAS(api, script_owner_tick) ||
        !SHVI_API_HAS(api, present_register) || !SHVI_API_HAS(api, world_get_all) ||
        api->game_build() != kBuild) {
        return SHVI_E_UNSUPPORTED;
    }
    shvi::api() = api;
    std::size_t image_size = 0;
    game_image = static_cast<const std::uint8_t*>(api->game_image(&image_size));
    if (!game_image || image_size != 184995840) return SHVI_E_UNSUPPORTED;
    if (!find_input_module()) {
        log("split: input ABI export unavailable");
        return SHVI_E_NOT_READY;
    }
    if (!coop::ProfileNativesAvailable(api)) {
        log("split: native inventory or damage API unavailable");
        return SHVI_E_UNSUPPORTED;
    }
    coop::poll_menu_key = poll_menu_input;
    for (const char* name : {
        "PLAYER_PED_ID", "DOES_ENTITY_EXIST", "GET_ENTITY_COORDS", "GET_ENTITY_FORWARD_VECTOR",
        "GET_ENTITY_HEADING", "GET_PED_BONE_COORDS", "IS_GAMEPLAY_CAM_RENDERING", "DELETE_PED", "IS_PED_DEAD_OR_DYING",
        "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", "TASK_GO_TO_COORD_ANY_MEANS", "TASK_STAND_STILL",
        "TASK_JUMP", "IS_PED_JUMPING", "IS_PED_FALLING", "IS_PED_IN_ANY_VEHICLE",
        "GET_VEHICLE_PED_IS_USING", "TASK_ENTER_VEHICLE", "TASK_LEAVE_VEHICLE", "IS_VEHICLE_DRIVEABLE",
        "GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS", "IS_VEHICLE_SEAT_FREE",
    }) {
        if (!api->native_exists(shvi::sdk::EngineHash(name))) {
            char message[140];
            std::snprintf(message, sizeof(message), "split: native unavailable: %s", name);
            log(message);
            return SHVI_E_UNSUPPORTED;
        }
    }
    const int result = api->present_register(coop::Present, nullptr);
    if (result != SHVI_OK) return result;
    const int registered = api->script_register(SHVI_THIS_MODULE, script, nullptr);
    if (registered != SHVI_OK) {
        api->present_unregister(coop::Present, nullptr);
        return registered;
    }
    if (api->keyboard_register(on_key, nullptr) != SHVI_OK) {
        log("split: using present-time F8 input");
    }
    const bool installed = coop::InstallViewport(game_image, image_size);
    viewport_ready.store(installed);
    log(installed ? "split: gameplay viewport hooks installed" : "split: gameplay viewport unsupported");
    return SHVI_OK;
}
