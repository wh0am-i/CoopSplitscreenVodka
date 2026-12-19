# Native player diagnostics

## Ownership on game build 1794606036 and VODKA 0.8.1

The F8 Story input test selects one device before SDL samples the frame. The second device never gets a separate inventory, save or HUD in this test. No actor is created. The viewport hooks are installed only on first use of the NPC prototype or in the relevant diagnostics. For a clean baseline run the device test before selecting the prototype.

| System | Producer and update | Consumer and selection | Lifetime | Evidence and unknowns |
|---|---|---|---|---|
| Physical inputs | Launcher samples each assigned device | SDL exposes one virtual gamepad to GameInput | Session, neutral on focus loss | VODKA 0.8.1 gameinput.rs joins pads through merged before title consumption |
| Player on foot | Story owns the player | GET_PLAYER_INDEX returns zero. GET_PLAYER_PED resolves that index to the PLAYER_PED_ID owner | Story | Read-only inspection of the title shows a null result for nonzero indices in the indexed resolver. The default sentinel redirects to the same global. No second registration API identified |
| Camera | Gameplay camera | Global gameplay coordinate and aim camera queries | Story | Only one owner observed in the API. Alternating render poses leaves gameplay ownership unchanged |
| Aim | PAD action group 0 | IS_PLAYER_FREE_AIMING uses the same indexed resolver | Story | Compare aim_action, attack_action, free_aim, aim_camera_global and p1_shooting. A pressed action alone does not establish aim |
| Weapon | Game inventory | Ready and shooting queries use the actor | Story | A ped accepting weapons does not establish a player inventory |
| Seats and prompts | Title interaction system | Selection and context unknown | Unknown | NPC tasks bypass the interaction path |
| Radar and wheel | Title HUD | Independent owner and viewport selection unknown | Unknown | No native second HUD registered |
| Save | Story | Active protagonist | Title session | The optional prototype sidecar has no role in the device test |

VI_GET_SECONDARY_PLAYER_PED follows a separate story manager. Never assign or release that character. Route C remains in effect until the host or SDK exposes a second initialized gameplay context or isolated per-owner consumers. A useful next trace would pair the input action update with the gameplay camera and HUD context selected by the same simulation tick. A second SDL device by itself would still be merged.

## Isolation modes

Use the launcher with `--diagnostic <mode>`. The same invocation with `--check` validates the package without starting the title. F8 lets you select the two devices. Close F8 and release its navigation buttons before the experiment. In free roam, F7 starts and stops the selected experiment. In `routed`, F7 writes an observation marker. Each launch starts with the experiment off. Launching with no arguments opens a single Story session. The NPC split requires explicit selection in F8.

| Mode | What F7 changes |
|---|---|
| `routed` | Writes a marker while observing input and the primary player |
| `actor` | Spawns or removes the same Abel model used by the baseline. This actor follows the game's default entity behavior and has no Coop profile or control tasks |
| `duplicate` | Copies the same presented frame into both halves |
| `same` | Alternates capture tickets while passing the native camera through unchanged |
| `same-reset` | Repeats `same` with the legacy upscaler reset at view transitions |
| `turn` | Alternates the original viewport and a 90-degree turn, presented full screen |
| `offset` | Alternates the original viewport and a 12 m world-X offset, presented full screen |
| `offset-split` | Uses the `offset` sequence with split composition enabled |

In the split experiments the compositor draws only the captured image. Use a detailed stationary facade and repeat the same controlled turn across modes. Hold the aim input on each assigned device separately, then open and close F8. The second slot is sampled for diagnosis and has no gameplay consumer in these modes.

Compare the launcher's `coop-diag host` records with the ScriptHook log by sequence and monotonic uptime. The launcher records sampled and published triggers and the SDL adapter's ready flag. The ScriptHook log records routed samples and the latest P1 trigger values requested by the host through SDL as `value:sequence`. A value of `-1` indicates that no SDL read was observed. The probe also records the global aim camera flag, observations from the primary player and the temporary actor, and gameplay camera coordinates. The script records the other protagonist as a separate entity and queries only the player index reported by the engine. A missing optional native is recorded as unknown.

Viewport observations report the pose passed to the game's publication call and which hooks ran. Present records contain observed tickets and copy ages. The current callback does not expose the originating submission or world tick. Those fields remain unknown. The reset experiment counts requests seen or injected at dispatch. Effective history use by the backend remains unknown.
