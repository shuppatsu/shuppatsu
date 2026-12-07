# Input subsystem: dengo3k.exe (3000-bandai, v1.00)

Scope: DirectInput setup, polling, keyboard and joystick decoding into mascon/brake notches
and button bits, calibration (`joystick.dat`), settings (`eeprom.dat`), and replay recording of
input. Sources: Ghidra decompilation in `re/decomp/dengo3k/`, `.data`/`.rdata` bytes read straight
from the exe (file offset = VA − 0x400000), and `objdump` for the few spots Ghidra didn't
decompile. The CD check is out of scope and was not examined.

Confidence tags: **confirmed** means it's read directly from code or data. **likely** means it's
inferred from usage. **guess** means it's a plausible reading that needs an experiment.

## 1. Function table

| Address | Suggested name | Role | Conf. |
|---|---|---|---|
| 0x004332e0 | `input_init` | `DirectInputCreateA(hInst, 0x500)`, QI → `IDirectInputA`, then keyboard init, joystick init, and mode sanity check | confirmed |
| 0x00433440 | `input_init_keyboard` | Creates GUID_SysKeyboard, QI → IDirectInputDevice2A, `c_dfDIKeyboard`, coop level 6 | confirmed |
| 0x00433d60 | `input_init_joystick` | Enumerates joysticks (FF preferred), `c_dfDIJoystick`, coop level 5, axis range ±1000, creates the ramp FF effect, loads `joystick.dat` | confirmed |
| 0x00434160 | `enum_ff_joystick_cb` | Copies guidInstance, sets `g_has_ff` (0x816838)=1, returns DIENUM_STOP | confirmed (objdump) |
| 0x00434190 | `enum_first_guid_cb` | Copies guidInstance or effect GUID, returns DIENUM_STOP (used for EnumDevices and EnumEffects) | confirmed (objdump) |
| 0x004333d0 | `input_poll` | Called once per frame. Polls the keyboard; polls the joystick when mode ≥ 4 and no Shift override; selects the active button word | confirmed |
| 0x004335d0 | `input_poll_keyboard` | GetDeviceState(256), per-key hold counters, keyboard notch logic for modes 0–3, keyboard button word | confirmed |
| 0x004341c0 | `input_poll_joystick` | Poll + GetDeviceState(DIJOYSTATE), digital/analog notch logic for modes 4–6, joystick button word | confirmed |
| 0x00433290 | `input_get_mode` | Returns control mode byte 0x856352 | confirmed |
| 0x00433270 | `input_is_analog_lever` | True when mode is 5 or 6 and no Shift override | confirmed |
| 0x004332a0 | `input_is_one_handle` | True for mode 3 or 5 | confirmed |
| 0x004332c0 | `input_force_notches(p, b)` | Sets power/brake unless analog levers are active (the game calls it with (0, 9) = EB at run start) | confirmed |
| 0x00434a00 | `controller_calibration_screen` | Settings menu entry 4 ("ADJUSTMENT"). Samples 6 mascon and 10 brake positions, writes `joystick.dat` | confirmed |
| 0x00434940 | `ff_play_jolt` | Gated on a running stage and driving (`0x855ff8 & 2`, `& 0x200`): sets the FF effect gain from the setting (3333/6666/10000) and Start(1). Called with every rail-joint click (0x422c20), every turnout click (0x4204d0) and, dead behind the gate, in the bonus game (0x41b810, 0x4241d0); directly or through 0x433260 (§11) | confirmed |
| 0x00434ed0 | `settings_load` | Reads `eeprom.dat` (0x35a bytes → 0x856020). Clamps mode to 0 if there's no joystick | confirmed |
| 0x00434f50 | `settings_save` | Writes `eeprom.dat` | confirmed |
| 0x0042a130 | `pump_messages_and_poll` | PeekMessage/Dispatch, then `input_poll` (unless 0x816984≠0 and 0x81696c=0), then audio update | confirmed |
| 0x004253c0 | `frame_yield` | Coroutine/task step = one game frame: runs tasks, frame counter 0x84c494++, `pump_messages_and_poll`, `replay_tick` | confirmed |
| 0x00407ac0 | `replay_tick` | Per frame: records an input event or plays one back | confirmed |
| 0x00407a00 | `replay_begin_segment` | At run/station start: restores from the replay if present, otherwise writes the initial event | likely |
| 0x0042e740 | `CReplay::record_input` | counter++; appends an event only when notch/brake/masks change | confirmed |
| 0x0042e7d0 | `CReplay::play_input` | counter++; applies the next event once its counter is reached, otherwise re-applies the current one | confirmed |
| 0x0042bd80 / 0x0042bdd0 | `CReplayEvent::set` / `::get` | Event field writer and reader | confirmed |
| 0x0042b930 | `pause_menu_select` | Menu list. Cursor from up/down edges, or **from the mascon notch** in analog-lever modes | confirmed |
| 0x0042a820 | `options_draw_controller_page` | Shows button legends per mode (and the keyboard legend while Shift is held) | likely |
| 0x00434fb0/0x00434fc0/0x00434fa0 | `lamp_flag_set/clear/reset` | Byte 0x829d16 gates the "J key → brake 0" debug path (§6) | guess |

## 2. DirectInput setup (`input_init`, 0x4332e0)

- `DirectInputCreateA(hInstance=0x816824, DIRECTINPUT_VERSION 0x0500)`, then QueryInterface with the
  GUID at 0x47ef18 (IID_IDirectInputA). Result goes to 0x8298a8. **confirmed**
- **Keyboard** (0x433440): `CreateDevice(GUID_SysKeyboard @0x47f048)`, QI to IID_IDirectInputDevice2A
  (0x47ef58), `SetDataFormat(c_dfDIKeyboard @0x4449f0)` (256-byte format),
  `SetCooperativeLevel(hwnd 0x81682c, 6 = DISCL_NONEXCLUSIVE|DISCL_FOREGROUND)`. Device ptr 0x8297a0.
  **confirmed**
- **Joystick** (0x433d60): **confirmed**
  1. `EnumDevices(DIDEVTYPE_JOYSTICK, enum_first_guid_cb, &guid, DIEDFL_ATTACHEDONLY)` picks the first
     attached joystick.
  2. `EnumDevices(DIDEVTYPE_JOYSTICK, enum_ff_joystick_cb, &guid, ATTACHEDONLY|FORCEFEEDBACK 0x101)`
     overrides it with the first FF joystick, if there is one, and sets `g_has_ff` (0x816838).
  3. If the GUID is still all-zero, there's no joystick (0x8298a4 = NULL).
  4. `CreateDevice` → QI Device2A, then `SetDataFormat(c_dfDIJoystick @0x444cd0)`, which is DIJOYSTATE (0x50 bytes)
     with DIDF_ABSAXIS.
  5. `SetCooperativeLevel(hwnd, 5 = DISCL_EXCLUSIVE|DISCL_FOREGROUND)`.
  6. `SetProperty(DIPROP_RANGE, DIPH_BYOFFSET)` for X (offset 0) and Y (offset 4): **−1000..+1000**.
     The game sets no dead zone or saturation.
  7. `EnumEffects(cb, &guid, DIEFT_RAMPFORCE=2)`, then `CreateEffect` with a DIEFFECT: flags
     OBJECTOFFSETS|CARTESIAN, duration 100 000 µs, gain 10000, no trigger, axes {X,Y}, direction
     {1,0}, and a ramp from −10000 to +10000. Pointer at 0x82979c.
  8. If `joystick.dat` opens ("rb"), it reads 24 bytes into 0x48c434 and 44 bytes into 0x48c44c (§5).
- After init, if there's no joystick and mode > 3, the mode is reset to 0 (keyboard). **confirmed**
- Access is **immediate mode only** (`GetDeviceState`). The game never sets a buffer size and never calls
  `GetDeviceData`. **confirmed**
- On a failed GetDeviceState it calls `Acquire()` once and retries. A second failure skips the device for
  that frame. The joystick also calls `Poll()` (vtbl +0x64) before each read. **confirmed**

## 3. Polling cadence

- `input_poll` (0x4333d0) is called from `pump_messages_and_poll` (0x42a130), which is called by
  `frame_yield` (0x4253c0) once per game frame. All blocking loops (menus, movies at 0x428f00,
  calibration) also spin on `frame_yield` or `pump_messages_and_poll`. **confirmed**
- So input is sampled **once per game frame**. The frame period comes from the main loop/timer (not
  covered here; see the tick-rate notes). All repeat, debounce and replay counters below count **frames**.
  **confirmed** (the frame-based counting); the rate in ms is set outside this topic.
- Order within a frame: keyboard first, then joystick. The joystick overwrites the shared notch
  variables and edge masks when it's active. **confirmed**

## 4. Control modes (byte 0x856352, settings item 0)

The mode indexes a 7×14-byte binding table at **0x47c980** (stride 14, hex dump below).
Bytes [0..3] are power-up, power-down, brake-up and brake-down. [4..7] are menu up, down, left and right.
[8..13] are button sources (§6). In modes 0–3 the values are DIK scan codes. In modes 4–6 they are
DIJOYSTATE button indices. 0xFF means unbound. **confirmed**

```
0x47c980 m0: d0 c8 cd cb | c8 d0 cb cd | 1c 39 1c 01 | 01 13
0x47c98e m1: 2c 1e cd cb | c8 d0 cb cd | 1c 39 1c 01 | 01 13
0x47c99c m2: ff ff ff ff | c8 d0 cb cd | 1c 39 1c 01 | 01 13
0x47c9aa m3: d0 c8 ff ff | c8 d0 cb cd | 1c 39 1c 01 | 01 13
0x47c9b8 m4: 11 10 13 12 | 10 11 12 13 | 00 01 00 01 | 02 13
0x47c9c6 m5: ff ff ff ff | ff ff ff ff | 00 01 00 01 | 02 13
0x47c9d4 m6: ff ff ff ff | ff ff ff ff | 01 00 01 00 | 02 13
```

Quirk (**confirmed** via objdump at 0x433b25/0x433bf4): the keyboard routine reads bytes [4..13] at
**absolute** addresses (always the mode-0 row) and only indexes [0..3] by mode. The joystick routine
indexes every byte by mode.

| Mode | Device | Levers | Conf. |
|---|---|---|---|
| 0 | keyboard | two-handle, arrows: ↓ = power+, ↑ = power−, → = brake+, ← = brake− | confirmed |
| 1 | keyboard | two-handle: Z = power+, A = power−, → = brake+, ← = brake− | confirmed |
| 2 | keyboard | direct: hold 1–5 = P1–P5 (nothing held = N); numpad 0–8 = B0–B8, numpad 9 = brake code 10 | confirmed |
| 3 | keyboard | one-handle: ↓ = toward power, ↑ = toward brake | confirmed |
| 4 | joystick, digital | stick as d-pad: Y+ = power+, Y− = power−, X+ = brake+, X− = brake− | confirmed |
| 5 | joystick, analog one-handle | single Y axis: positive = power, negative = brake (fixed thresholds) | confirmed |
| 6 | joystick, analog two-handle (Densha de GO! controller) | Y = mascon, X = brake, nearest calibrated position | confirmed |

The mode 6 = official Densha de GO! gameport controller pairing is **likely**: two axes match the INF, and only
mode 6 uses the calibration file.

### 4.1 Notch state

- `g_power` **0x829d00** (int): 0..5 = N, P1..P5. **confirmed**
- `g_brake` **0x829d04** (int): 0 = released, 1..8 = B1..B8, **9 = EB** (the highest value keyboard
  modes 0/1/3 reach, and the 10th calibrated position). **10** is produced only by mode 2 (numpad 9) and
  mode 5 (Y < −950). The cab brake sprite table at 0x46540c maps 0..10 → sprites 9..18, with 9 and 10
  **both** on sprite 18, so 10 is shown as EB. **confirmed** (values); meaning of 10 vs 9 in physics:
  **guess** (EB variant or handle-removed). This needs the physics note.
- Mascon sprite table at 0x46543c: P0..P5 → 0x50d..0x512. **confirmed**
- At each run/station start, digital modes force (P0, EB=9) via 0x4332c0. Analog modes keep the
  physical lever and wait on a game flag (0x4080d0 → 0x4137e0). **confirmed** (forcing), **guess**
  (that the wait is a "set the handle to EB" prompt).
- At the title, **EB (9) + P3** held together sets a flag passed to 0x435490 (flag 0x40000 context). This is an
  easter-egg or hidden-option trigger. **likely** (purpose unknown).

### 4.2 Key repeat and edges (keyboard modes 0/1/3, joystick mode 4)

Per-key `u16` hold counters: keyboard at 0x829b00[256] (DIK index), joystick buttons at
0x829900[32]. A counter is 0 when released and increments every frame while held. **confirmed**

A step fires when `count == 1` (press) **or** `count > 8 && count % 3 == 0`, i.e. on the press, then
on frames 9, 12, 15, … while held. **confirmed**

Limits:
- Power+: up to 5. Power−: down to 0. Repeat applies to both. **confirmed**
- Brake+ (two-handle): press reaches 9 (EB), repeat stops at **8**, so holding never slides into EB.
  Brake− goes down to 0. **confirmed**
- One-handle (mode 3), toward-power: if brake > 0 → brake−1 and power=0; else power+1 up to 5.
  **Repeat won't leave neutral**: from N it needs a fresh press. Toward-brake: if power > 0 →
  power−1 and brake=0; else brake+1 up to 9 on a press. Repeat won't leave N and stops at 8. So N and EB are
  detents. **confirmed**
- Mode 2: power is recomputed every frame from held digits (lowest held digit wins). Brake changes on the
  numpad press frame. **confirmed**

### 4.3 Mode 4 (digital joystick)

Axes become virtual buttons in DIJOYSTATE.rgbButtons: Y < −499 → btn16, Y > 499 → btn17,
X < −499 → btn18, X > 499 → btn19. After that the same repeat logic runs as for the keyboard. **confirmed**

### 4.4 Mode 5 (analog one-handle, Y axis, fixed thresholds)

| Y range | Result |
|---|---|
| ≥ 901 | P5 |
| 701..900 | P4 |
| 501..700 | P3 |
| 301..500 | P2 |
| 101..300 | P1 |
| −50..100 | N (B0) |
| −150..−51 | B1 |
| −250..−151 | B2 |
| −350..−251 | B3 |
| −450..−351 | B4 |
| −550..−451 | B5 |
| −650..−551 | B6 |
| −750..−651 | B7 |
| −850..−751 | B8 |
| −950..−851 | 9 (EB) |
| < −950 | 10 |

The thresholds are code constants in 0x4341c0. The power side always forces brake=0 and vice versa. **confirmed**

### 4.5 Mode 6 (two-handle, calibrated)

- **Mascon** from **Y**: updated only while `Y < 951`, otherwise it holds the previous value. It picks the index
  of the nearest of the 6 calibration values at 0x48c434 (P0..P5). A tie keeps the lower index. **confirmed**
  (why 951 is the gate is a **guess**: an axis pegged at +1000 means a disconnected or unread gameport.)
- **Brake** from **X**: updated only while `X ≤ cal_brake[10] + 50`. It picks the nearest of 11 values at
  0x48c44c (B0..B8, 9, 10). **EB debounce:** when the nearest is 9, counter 0x829d0c must exceed 5
  (6 consecutive frames) before brake becomes 9. Until then the previous brake is held. Any other
  position resets the counter and applies immediately. **confirmed**
- Because calibration writes `cal[10] = cal[9]` and ties favour the lower index, brake 10 is
  unreachable in mode 6 with game-written calibration. **confirmed**
- Default calibration (exe .data, used when `joystick.dat` is absent). **confirmed**:
  - mascon Y: `0, −102, −310, −480, −730, −1000`
  - brake X: `0, 39, 116, 165, 235, 285, 340, 366, 392, 426, 426`

  So power runs toward −Y and brake toward +X, using only about a quarter of the X range. This fits a gameport
  resistive lever after the driver's own scaling. **likely**

## 5. Calibration ("ADJUSTMENT") and persistent settings

- `controller_calibration_screen` 0x434a00 (settings menu 0x42a1c0, case 4). **confirmed**
  - Mascon pass: 6 prompts (sprites 0x4b1..0x4b6). Each waits for a confirm edge (bit 0x1000) and stores
    the current Y. A cancel edge (0x2000) aborts without saving.
  - Brake pass: 10 prompts (sprites 0x4a7..0x4b0), storing X. Entry 10 duplicates entry 9.
  - Sound 0x17 plays per sample and 0x13 on abort. **confirmed** (ids passed to 0x41fda0;
    oracle v28c-calibrate with a virtual uinput lever: a full calibration and one cancelled
    after a sample, every start on the original's row).
  - Writes **`joystick.dat`** ("wb", relative path = current directory): **24 bytes = 6×i32 LE mascon Y**,
    then **44 bytes = 11×i32 LE brake X**. Total 68 bytes, no header. **confirmed**
  - The raw axes (0x8298b0/b4) are only refreshed by the joystick poll, which runs only in modes 4–6 without
    Shift. In keyboard modes the screen samples stale values. **confirmed**
- Neither the registry nor an INI file holds input settings. **confirmed** for the functions above.
  Everything is in `joystick.dat` and **`eeprom.dat`** (0x35a bytes, mirrored at 0x856020, loaded at
  0x434ed0 and saved at 0x434f50). Input-related bytes. **confirmed**:
  - file +0x332 (0x856352): control mode 0..6
  - file +0x333 (0x856353): FF strength 0..3 (0 off, gains 3333/6666/10000). Only offered if `g_has_ff`. Default 2 (並, image byte 0x467aa1). §11.
  - +0x334, +0x335: settings items 4/5 (0x42a460). Item 5 changes HUD sprites (0x40f7e0). **likely**
  - +0x006 bits 14–15 → 0x829d10 (settings item 1; difficulty-like index used across the game). **likely**

## 6. Button word (PS1-pad style, active-low)

After each poll the game builds a 32-bit **held** mask `C` (bits set = pressed) and stores three
active-low words. Bit **clear** = true. **confirmed** (0x4335d0 tail, 0x4341c0 tail):

- `0x48c420` keyboard held (`~C_kb`), `0x48c424` joystick held (`~C_joy`)
- `0x48c428` **active held** = keyboard or joystick word (joystick when mode ≥ 4 and no Shift)
- `0x48c42c` **pressed this frame** = `~(C & ~C_prev)`
- `0x48c430` **released this frame** = `~(~C & C_prev)`

Bit sources (`[n]` = binding-table byte):

| Bit | Source | Mode 0–3 key | Mode 4/5 joy | Mode 6 joy | Use in game | Conf. |
|---|---|---|---|---|---|---|
| 0x10 | [4] repeat-pulse | ↑ | btn16 (Y−) | – | menu cursor up | confirmed |
| 0x20 | [5] repeat-pulse | ↓ | btn17 (Y+) | – | menu cursor down | confirmed |
| 0x80 | [6] repeat-pulse | ← | btn18 | – | menu left | likely |
| 0x40 | [7] repeat-pulse | → | btn19 | – | menu right | likely |
| 0x01/0x02/0x04/0x08 | [4..7] held | ↑ ↓ ← → | same | – | held directions | confirmed |
| 0x100000 | [8] held | Enter | btn0 | btn1 | driving: toggles HUD overlay (0x856c70) and acts at stop/door events (0x40c4e0); title skip | likely |
| 0x100 | [9] held | Space | btn1 | btn0 | driving: **horn** (held/press logic 0x40c4e0 L264, 0x40acd0) | likely |
| 0x1000 | [10] held | Enter | btn0 | btn1 | menu **confirm**, movie skip | confirmed |
| 0x2000 | [11] held | Esc | btn1 | btn0 | menu **cancel** | confirmed |
| 0x800000 | [12] held | Esc | btn2 | btn2 | **pause** (0x4080d0 → 0x42b7f0), also skips replay | confirmed |
| 0x4000 | [13] press only (kbd) | R | – | – | no reader found | confirmed (no use) |

- In joystick mode the keyboard still contributes: Esc → 0x802000 (pause + cancel), R → 0x4000,
  Enter → 0x1000. **confirmed** (The port also passes Space → horn and Enter → A while driving:
  decided port behaviour, §10.3.)
- **Control-mode changes** (options, `Options_Set` 0x42a474 only stores the mode). **confirmed**
  (oracle v27-options, v28-calibrate):
  - Between keyboard modes the hold counters and the previous word carry on: the Enter that
    applies the new mode does not press again.
  - Into a joystick mode the first poll reads nothing (no buttons, the notches stay as the
    keyboard left them), and the next poll takes its edges from the joystick decoder's own
    previous word: a key still held presses again. So applying mode 6 with Enter moves the
    options cursor to the old keyboard power notch (P5 after six presses of ↓ on the value
    page: 距離メーター) and opens that page a tick later. Why the first read is empty is a
    **guess** (the device's first read after the change fails). The port does the same
    (`Controls::keep_state_of`).
- Bits 0x200, 0x400 and 0x8000000 are tested (0x425680, 0x4253c0) but never produced. They are arcade
  leftovers. **likely** (no `or`/store of bit 27 into an input word anywhere in the exe). 0x8000000 is
  the TEST switch: when it is pressed and `0x856d60` is set, `Task_Tick` (0x4253fb) runs the arcade
  test menu 0x421e10 (MONITOR / SWITCH / SOUND TEST / CONFIGURATION / …, table 0x471890), which is
  therefore unreachable on PC.
- **Shift override:** LShift (DIK 0x2a) or RShift (0x36) held → flag 0x829d08. The joystick poll is then skipped
  and the keyboard word becomes active. This is only allowed outside driving or while paused
  (`(0x855ff8 & 2)==0 || (0x855ffc & 4)`). **confirmed**
- **Debug letter bitmask** 0x816828: Q..P → bits 0..9, A..K → bits 8..15 (overlapping). Its only
  reader: **J** (bit 14) held while byte 0x829d16 is set forces brake 0 (0x4333d0). 0x829d16 is set or
  cleared by scripted events (0x40e860, 0x422910) and drives a lamp sprite (0x434fd0). **guess**:
  ATS/EB-reset debug aid.
- Pause menu (0x42b930): in analog-lever modes the cursor follows the **mascon notch** (moves at most
  one step per frame toward `g_power`). Otherwise it follows the 0x10/0x20 edges. **confirmed**

### 6.1 Key-mapping summary (keyboard)

| Action | Mode 0 | Mode 1 | Mode 2 | Mode 3 |
|---|---|---|---|---|
| Power + | ↓ (DIK_DOWN 0xd0) | Z (0x2c) | hold 1..5 (0x02..0x06) = P1..P5 | ↓ toward power |
| Power − | ↑ (0xc8) | A (0x1e) | release digits | ↑ toward brake |
| Brake + | → (0xcd) | → | Numpad1..8 = B1..B8, Numpad9 = 10 | ↑ (past N) |
| Brake − | ← (0xcb) | ← | Numpad0 = release | ↓ (past N) |
| Horn | Space (0x39) | Space | Space | Space |
| A / confirm | Enter (0x1c) | Enter | Enter | Enter |
| Cancel | Esc (0x01) | Esc | Esc | Esc |
| Pause | Esc | Esc | Esc | Esc |
| Menu nav | arrows | arrows | arrows | arrows |
| Force keyboard in menus | Shift | Shift | Shift | Shift |

Numpad DIKs: 0=0x52, 1=0x4f, 2=0x50, 3=0x51, 4=0x4b, 5=0x4c, 6=0x4d, 7=0x47, 8=0x48, 9=0x49.
There's no dedicated EB key in modes 0/1/3. EB is reached with one more press after B8. **confirmed**

## 7. Replays (CReplayEvent, 自動運転)

The manager is the global `CReplayMgr` at 0x8168a0; its flags are fields: `+0xc4` 0x816964
playback, `+0xc8` 0x816968 the current station plays back, `+0xcc` 0x81696c stopped, `+0xd0`
0x816970 the segment's tick counter, `+0xd4` 0x816974 自動運転 (the R toggle of the train list,
menus.md §6.2), `+0xd8` the recorded difficulty, `+0xdc` the difficulty to restore, `+0xe0`
0x816980 a segment is active. The file is `REPLAY.DAT` (loaders.md §10). **confirmed** (code
read, 2026-12-01)

- **Hierarchy**: rank = difficulty 0..3, round = select stage (0x407900: the route, 0x14 for
  route 10 with `0x48ddf0`), station = segment (index `0x856d78`, 0xff for the coupling bonus
  game), event = one input change. **confirmed**
- **Stage start** (0x407900 in `Stage_Run`, also after 始発駅に戻る): with 自動運転 on and the
  stage's round stored at the current difficulty (0x42e4e0), playback (0x42e520(d, s, 1) copies
  the round); otherwise a new, empty round is recorded (0x42e520(d, s, 0)). **confirmed**
- **A station's set-up** (0x407b80, called by 0x40d340 after a stop and 0x40d620 when passing):
  recording stores the global tick `0x84c494` in the station (`m_nCounter`, 0x42e9c0); playback
  restores it when one was stored (0x42e9e0). **confirmed**
- **A segment starts** (0x407a00): after the setup tick before the departure wait (`(0)`), at a
  passed station inside 0x40dad0 after 0x40d620, and for the bonus game after its creation
  (`(1)`, station 0xff). Unless stopped: a stored segment is played (0x42e950(st, 1); the first
  event applied with **its global tick** through 0x42ea50); else its event list is restarted
  with the current input as event 0 (0x42ea10). **confirmed**
- **Which tick is stored.** After a stop and at a segment start the calls run in the stage
  coroutine between two `Task_Tick`s, so they see the last tick's count. At a pass, the
  coroutine runs 0x40dad0 *before* the tick's tasks and its `++`, so the station and its event 0
  store the count before that tick: one less than the tick's own, and one less than the event
  the next tick records (`t = station + counter`). **confirmed** (a port-recorded file stored
  them one higher and the original's playback jumped the counter back at every pass, 2026-12-03)
- **Trace rows during playback.** A stored tick written in the middle of a tick (at a pass, or
  an event out of step with the counter) is seen as a new tick by any `PeekMessageA` later in
  that tick: the window loop 0x430230 and 0x449540 peek too (with `PM_REMOVE`). The hook
  therefore writes rows only from the pump's own call (0x42a130: no filter, `PM_NOREMOVE`);
  before that, playback traces had extra rows holding part of a tick. `trace-replay --drive`
  takes a jump of the logged counter as an input (the replay's stored tick). **confirmed**
  A stored tick below the original's own count winds the counter back, so the next tick
  repeats a logged value; since 2026-12-03 the hook writes one row per unpaused `Task_Tick`
  (pause = `0x855ffc & 4`, logged as `game_flags`) instead of one per new counter value, which
  had dropped that row (stage 6, station 5: stored 14190, own count 14191). **confirmed**
- **Weather at a pass.** When the pass starts a sky fade (§ weather, `%3`), the fade splits the
  tick with an extra `Task_Tick` mid-body, and the segment start 0x407a00 runs in the resumed
  tick: event 0 stores the count after the split. At a stop (0x40d340, `%4`) the restore
  0x407b80 runs before the weather test. **confirmed** (stages 7 and 9 played back, 2026-12-03)
- **Bonus game.** `Stage_Run` creates the game and calls 0x407a00(1) between ticks, then loops
  `Task_Tick`, then 0x407ab0 after the last `replay_tick`. **confirmed** (stage 11 played back,
  bit-exact, 2026-12-03)
- **Every unpaused frame** (`replay_tick` 0x407ac0 from `frame_yield`, while `+0xe0` and not
  stopped): recording (0x42e740) counts the tick and appends an event when the notches or any of
  the three words changed, the words reduced to bits **0x100100** (horn, A) and stored active low
  (`~(~word & 0x100100)`). Playback (0x42e7d0) counts the tick and, once the next event's counter
  is reached, applies it **with its global tick**; otherwise it applies the current one again
  without the tick. It overwrites `g_power`, `g_brake` and the three words; a real Esc press
  passes through (bit 0x800000 cleared) so the player can pause. **confirmed** (0x42a130 skips
  the real poll 0x4333d0 while 0x816984 is set and not stopped; what sets 0x816984 when is not
  read: **guess** that it is playback)
- **A segment ends** (0x407ab0 → 0x42e970) after the station result, when passing a station and
  after the bonus game. **confirmed**
- **The run ends** (after `Stage_Run`'s station loop): recording a cleared run without a continue
  calls 0x4079c0: when the stage already has a replay at any difficulty (0x42e450) it stops the
  manager and asks 運転を記録しますか? (`Dialog_Run(0x47c858, 0)`, cursor on はい, via 0x42bc40),
  else keeps it unasked; keeping (0x42e590 with 1) removes the stage's replay at another
  difficulty (0x42d740) and stores this one. Any other end drops the recording (0x42e590(0)).
  The time-over branch stops recording (0x42e980(1)), so a run with a continue is never kept.
  **confirmed**
- **Playback ends** after the station whose next segment was not recorded (0x42e920) and goes
  to the title without the report card, name entry or banner; a time-over goes to the title
  too, with no continue. Afterwards the difficulty is restored (0x42e4b0) and 自動運転 switched
  off (0x42e870(0)). **confirmed**
- The port's check aid `shuppatsu play --keep-failed-replay` also keeps the recording of a run that
  ended without a clear (derailment, time-over, quit). The original plays such a file back to the
  game over, so failure paths can be compared against it (rules.md trace table, `*-fault-*`).

Implication for the reimplementation: power and brake are **integer notch indices captured after
decoding**. Analog calibration and repeat are never replayed. Replays are deterministic only if
physics consumes the input at the same frame cadence; the restored global ticks keep the
tick-dependent parts (the station weather, the AI trains' random speeds) in step.

**Port** (`crates/shuppatsu/src/replay.rs`, hooks in `play.rs`): the same rules on the decoded
input of `Play::poll`: a station's set-up at `finish_station` and at `RuleEvent::StationPassed`,
a segment's start after the setup tick's poll, at a pass before the poll and when the bonus game
appears; paused ticks neither record nor play. The file is the original's format,
`REPLAY.DAT` next to the save, written when a replay is kept (with `save_on_change`, else at
exit). Verified 2026-12-01: stages 0 and 14 (stops, passes, the EF63 bonus game) recorded with
the autopilot and played back give the same 197 tick events, arrival ticks and stopping
distances, on PC and on Dreamcast data, from `shuppatsu play --replay` and through the menus.
A `REPLAY.DAT` written by the original (2026-12-03: stage 0 at difficulty 1, driven through the
oracle hook, the game quit through ゲーム終了) parses and writes back byte for byte (test
`replay::tests::an_original_file_reads_and_writes_back_identically` with
`SHUPPATSU_ORIGINAL_REPLAY`), and the port's playback of it stops 1.8479829 m short, the
original's own trace value to the last bit. The other way round (2026-12-03): a `REPLAY.DAT` the port
recorded of stage 2 at difficulty 0 (six stops and the coupling minigame) plays back in the
original's 自動運転 with every stopping distance the port's to the last digit and the same
59 s left at the clear. Its stations confirm the model: a passed station's
stored tick is its first event's, station 0 has none (−1), and the set-up after the last stop
leaves an entry without a segment.
Check aids: `--replays <file>` (both binaries) and `shuppatsu play --replay`.

## 8. Notes for shuppatsu-engine / shuppatsu

- Model input as `{power: 0..=5, brake: 0..=10, held/pressed/released: u32}` sampled once per sim
  frame. Apply the repeat rule (press, then every 3rd frame from frame 9) and the EB rules (no repeat
  into 9; mode 6 EB needs 6 frames).
- Arcade-faithful keyboard defaults = mode 0. The binding table, thresholds and default calibration can
  be read from the exe at runtime (0x47c980, 0x48c434..0x48c477) instead of hardcoding them.
- Real Densha de GO! controllers: the PC gameport version shows up as 2 axes. Modern USB Densha de GO! controllers
  (PS1/PS2 via adapter, or the 2000s USB TCPP) are **not** handled by this exe. Our engine
  will need its own decoders that output the same notch integers. The mode 6 nearest-point method and
  `joystick.dat` format are the faithful path for axis-style devices.

## 9. Open questions

1. What do brake codes 9 and 10 mean in physics: EB vs "handle removed"? Is 10 ever distinct?
   That needs the train-physics note (who reads 0x829d04; no direct reader outside input/replay/HUD was
   found).
2. Mode 6 reads button 2 for pause, but the INF declares only 2 buttons. Does DGOC44.DLL report a third
   (START)? This needs the driver or a real device.
3. ~~Is the FF effect ever triggered?~~ Yes: with every rail-joint and turnout click while
   driving; the bonus game's calls are dead behind 0x434940's driving gate (§11.1).
4. Frame rate (ms per poll) is outside this note.
5. What does the J-key/0x829d16 path do, and should it be kept?

## 10. Port notes (shuppatsu)

Implementation: `crates/shuppatsu/src/input.rs` (keyboard, shared button word) and
`crates/shuppatsu/src/gamepad.rs` (joystick modes, calibration, modern controllers).

### 10.1 What is read from the exe at runtime

- Binding table rows 0–6 (0x47c980). The keyboard always uses the mode-0 button slots [4..13]
  (the absolute-address quirk of §4). The joystick uses its own row.
- Default calibration: 17 × i32 at 0x48c434 (6 mascon, 11 brake).
- The 0x4341c0 thresholds are taken from the instruction immediates, and the opcode bytes are
  checked first, so a different exe fails loudly instead of decoding garbage. **confirmed**
  (`gamepad::tests::tables_from_exe` matches §4.3–4.5):

| Constant | Instruction | Value |
|---|---|---|
| mode 4 X−/X+ | 0x43425f `cmp eax,imm32; jg`, 0x43426f `cmp eax,imm32; jl` | −500 / 500 (axis ≤ −500 or ≥ 500) |
| mode 4 Y−/Y+ | 0x434282, 0x434292 | −500 / 500 |
| mode 5 brake chain (B10..B1) | 0x434442 … 0x43450d (`3d` imm32), 0x434527 (`83 f8` imm8) | −950, −850, …, −150, −50 (`y < limit`) |
| mode 5 power chain (P5..P1) | 0x43453e … 0x43458e, 0x4345a8 (imm8) | 900, 700, 500, 300, 100 (`y > limit`) |
| mode 6 mascon gate | 0x43431c `cmp ebx,imm32; jle` | 950 (decode while y ≤ 950) |
| mode 6 brake margin | 0x43436e `add eax,imm8` | 50 (decode while x ≤ cal[10]+50) |
| mode 6 EB debounce | 0x4343d6 `cmp eax,imm8; jg` | 5 (EB after the 6th poll) |

The mode 5 split between the brake and power chains is `y < 0` (0x43443a, `cmp eax,edx` with
edx = 0). The repeat rule (press, then from frame 9 every 3rd frame) is the same code pattern
repeated inline. It is kept as a constant in `input::repeat_pulse`.

### 10.2 Behaviour reproduced

- Mode 4: the axes set virtual buttons 16–19, OR'd over the device buttons. The levers and the menu
  pulses then run through the keyboard repeat rules, including "press reaches EB, repeat stops at B8".
- Mode 5: Y < 0 picks the brake chain with power = 0, otherwise the power chain with brake = 0.
- Mode 6: nearest calibrated value, with ties going to the lower index. Each handle has its gate and
  holds its value outside it. EB needs 6 consecutive polls (the counter clamps to 5 after applying),
  and any other position applies at once and resets the counter. Code 10 is unreachable with a
  game-written calibration.
- Station start: P0/EB is forced only in digital modes. Modes 5 and 6 keep the handle (0x4332c0).
- Button word: per-device edges (pressed = held & ¬prev). In joystick modes the original's
  keyboard still contributes Esc → pause+cancel, Enter → menu confirm (0x1000 only, so **not**
  the driving A button 0x100000), and R → 0x4000; its Space does **not** horn. The port lets
  more through (decided, §10.3).
- Shift override: `Controls::poll(down, shift_allowed)`. Shift skips the joystick poll and the
  keyboard word becomes active. The levers hold.
- Mode fallback: if a joystick mode is selected with no gamepad connected at start, the port drops
  to keyboard mode 0, as `input_init` does.
- Calibration (`Calibrator`): 6 mascon Y samples, then 10 brake X samples, each on a menu-confirm
  edge. Confirm wins over cancel in the same tick, and cancel aborts. cal[10] = cal[9].
  `joystick.dat` is the same 68-byte LE image. A short file only overlays the whole i32s it contains
  (like the two `fread`s into the live table).
- `ButtonState` now also carries `menu_confirm_pressed` (0x1000), `pause_pressed` (0x800000)
  and the whole `word` (held/pressed/released, active-high, bits in `input::bits`).

### 10.3 Port choices (deviations, each a candidate config option)

| Choice | Original | Port | Why |
|---|---|---|---|
| Unplugged mid-run | GetDeviceState fails twice, so the stale word is kept, edges included | levers hold, buttons release | a stale "pressed" edge would re-fire every tick |
| Keyboard alongside a controller (**decided port behaviour**, on by default, setting `keyboard_with_controller`, docs/settings.md) | modes 4–6: only Esc (pause + cancel), Enter (menu confirm 0x1000) and R reach the game; Space and the driving A bit 0x100000 are dropped, so the keyboard cannot horn or confirm ATS while driving (§6) | the keyboard's Space (horn 0x100) and Enter (A 0x100000 + menu confirm) also pass, OR-ed with the pad's buttons before the edges are taken (one edge while either holds); the levers still come only from the controller; Shift override and the unplug rule above unchanged (`Joystick::poll`; test `gamepad::tests::keyboard_drives_buttons_alongside_a_mode_4_pad`) | user decision: the keyboard always works. Applies with `hybrid_input` off; on, the whole keyboard counts (§10.6) |
| Calibration file location | current directory | caller passes the path (`--joystick-dat`) | no writes into the install dir |
| gilrs filters | DirectInput, no dead zone | gilrs default filters off (no dead zone or jitter filter) | keeps the thresholds meaningful |
| FF ramp effect | a 100 ms ramp jolt at each rail-joint and turnout click while driving, on the acquired joystick of modes 4–6 (§11.1) | a dual-motor rumble pulse on any pad that can vibrate, in every control mode with `hybrid_input` (§11.3) | modern pads have rumble motors, not a positional force; the keyboard-mode limit is a DirectInput acquisition side effect |

### 10.4 Modern controllers (enhancements, all opt-in)

**Generic gamepad (`PadProfile::Generic`)**, with `hybrid_input` off (on, a pad in modes 0–4 uses the Xbox layout of §10.6): produces a `DIJOYSTATE`-like `JoyState`:
- X/Y come from the left stick, scaled to ±1000. +Y is stick **back**, as in DirectInput, so back means power+
  in mode 4 and the power side in mode 5, like the arcade one-handle lever. The d-pad (buttons or
  hat axes) overrides the stick with ±1000.
- Face buttons are placed on the DirectInput index that the mode's binding row names, so roles
  are the same in every mode: **South (A/✕) = A + menu confirm, East (B/○) = horn + cancel
  (shared, as in the original), Start = pause.**
- In mode 6, a USB lever device that reports its handles as two plain axes (gameport-style) works
  through the faithful nearest-calibrated path after `shuppatsu pad calibrate`.
- Device choice: the first gamepad with force feedback, otherwise the first one (like 0x433d60).
  Hot-plug re-picks.

**Button-combination controllers (`PadProfile::Combo`)**: the PS1/PS2 Densha de GO! two-handle
controllers (and similar), seen through a PS→USB adapter, report notch positions as **combinations of
buttons/d-pad** rather than axes. The local research came up with:
- gilrs' bundled SDL_GameControllerDB has no Densha de GO! entries. The only Taito entries are Egret II.
- The hwdata `usb.ids` lists Taito Corp. as VID **0x0ae4**, with no product IDs.
- No offline source gives the combination tables, so **no built-in table is shipped**. Any table
  written from memory would be unverified.

Instead the port **learns** the table: `shuppatsu pad learn --combo <file>` records the set of
active raw inputs at P0..P5 (brake handle left alone) and at B0..EB (power handle left alone).
Raw inputs are gilrs button codes, plus axis codes past ±0.5 for hat-style d-pads. An input
belongs to a handle if it changes across that handle's positions. Inputs that never change are
ignored. When decoding, an exact match on the handle's inputs gives the notch. An unknown pattern
(mid-transition) holds the handle. The notches go through mode 6, so the EB debounce and the
"analog lever" behaviour (no forced EB at station start, pause cursor follows the mascon) apply.
The file format is text, starting with `shuppatsu-combo 1` (files from before the rename start with `ddg-combo 1`, still read), then `power <n> <hex inputs…>` and `brake <n> …`.

**Needs hardware**: everything in 10.4, and the generic mapping on a real pad (stick sign
conventions per gilrs backend). It also needs: whether a USB one-handle controller (for example the Switch-era
ones) reports its lever as an axis compatible with mode 5's fixed thresholds or needs a calibrated
one-handle mode (not implemented, open), and the button mapping for the combination pads
(currently South/East/Start, excluding any input a handle uses).

### 10.5 Tools

`shuppatsu pad monitor|calibrate|learn [--mode 4..6] [--joystick-dat F] [--combo F]`.
`monitor` prints notch and word changes (Enter = station-start reset). Without `--mode` it reads
the pad as the game does by default (`hybrid_input`, keyboard mode 0, Xbox layout); it also
prints the pad's identity (name, vendor:product, SDL GUID, mapping source), every button and axis
gilrs names with its value, the raw evdev codes on Linux, and the resulting Xbox-layout reading. `calibrate` runs the
ADJUSTMENT sequence with Enter as the confirm and writes `joystick.dat`. `learn` records a combination table.

### 10.6 Hybrid input (setting `hybrid_input`, on by default; enhancement)

The original reads one device, the one the options select (`control_mode`, §4). With
`hybrid_input` the keyboard and a gamepad are both live in every control mode. Off gives the
original's one-device behaviour exactly, with `keyboard_with_controller` (§10.3) as before;
on supersedes `keyboard_with_controller` (the whole keyboard counts), so old configs keep
working. Implementation: `crates/shuppatsu/src/hybrid.rs` (pure pieces) and
`gamepad::Controls::poll_hybrid`. Port behaviour, so no confidence level applies; the tests are
named below.

**Devices.** The keyboard keeps its selected mode (0–3); in the controller modes it uses mode
0's keys. A gamepad is opened in every mode (none in headless runs, which stay deterministic)
and followed through hot-plugging. In modes 0–4 it is read in the Xbox layout. In modes 5/6
(or with a learned combination table) the selected handle decoder (§4.4–4.5, the
`Joystick`) reads it, and its buttons follow that mode's binding row, as they do with
`hybrid_input` off. The decoder needs its device at start, as `input_init` does. Without one,
the mode falls back to keyboard mode 0 and a pad connected later is read in the Xbox layout.

**Xbox layout** (`hybrid::ModernPad`; tests `hybrid::tests::xbox_mapping`,
`hybrid::tests::twin_sticks_step_power_and_brake`):

| Pad | Driving | Menus |
|---|---|---|
| D-pad ↓ ↑ | power + / − | cursor down / up |
| D-pad → ← | brake + / − (past B8 = EB) | right / left |
| Left stick ↓ ↑ (past half travel, like mode 4's ±500) | power + / − | cursor down / up |
| Left stick → ← | — | right / left |
| Right stick ↑ ↓ | brake + / − (past B8 = EB) | — |
| LT / LB | power + / − | — |
| RT / RB | brake + / − | — |
| A | A bit 0x100000 (Pro-mode panel, ATS confirm) | menu confirm 0x1000 |
| B | — | cancel 0x2000 |
| View | issue mark (docs/marks.md) | issue mark |
| X | horn 0x100 | — |
| Y | R 0x4000, press frame only, like the keyboard's | — |
| Menu | pause 0x800000 | pause |

**Twin sticks.** The left stick is the power handle and the right stick the brake handle, both
stepped like the d-pad: the sticks centre themselves, so a stick past half travel
(`STICK_STEP` = 0.5) holds that lever direction and steps one notch, holding it repeats with
the original's repeat rule, and it lets go below `STICK_RELEASE` = 0.35 (hysteresis, so a
stick resting near half travel never chatters into extra steps; a stick resting a few percent
off centre, like the measured 34354 of 0..65535, holds nothing). Direction: the left stick
pulled toward the player (down) is more power, matching the d-pad (↓ = power +, keyboard mode
0) and the arcade one-handle lever pulled back (`hybrid::STICK_PULL_IS_MORE`); the right stick
pushed away (up) applies the brake and pulled back releases it, the user's preference after
testing a real pad (`hybrid::BRAKE_PULL_IS_MORE` = false). Flipping either constant needs the
arrows of `pad_power_dpad` / `pad_brake_stick` swapped too. The left stick's → ← are menu
directions only; the right stick never moves the menu cursor.

**Shoulders.** The left side is power and the right side brake, as the sticks: LT power +, LB
power −, RT brake + (apply), RB brake − (release), so the trigger is always "more" and the
bumper "less" (the user's choice after testing a real pad; earlier builds had power on the
right and brake on the left). The controls page rows `pad_power_shoulders` /
`pad_brake_shoulders` show the LT LB and RT RB glyphs (`front::options`).

**Triggers.** LT/RT are analog: pressed at `TRIGGER_PRESS` = 0.5 of their travel, released
below `TRIGGER_RELEASE` = 0.35 (test `hybrid::tests::stick_and_trigger_hysteresis`).

**Reading the pad** (`gamepad::generic_inputs` over a `PadReading`; tests
`gamepad::tests::bluetooth_xbox_pad_without_a_mapping`, `gamepad::tests::mapped_and_xpad_triggers`).
gilrs names a pad's inputs from an SDL mapping (its bundled SDL_GameControllerDB, or
`SDL_GAMECONTROLLERCONFIG`) when the pad's GUID is listed there exactly; otherwise it names the
kernel's codes itself, which loses the triggers and the right stick of the Bluetooth Xbox pads.
Measured on an Xbox Wireless Controller over Bluetooth (045e:0b13, version 0x0521, GUID
`050000005e040000130b000021050000`, not in gilrs 0.11.2's database, which lists versions
0x0501, 0x0505, 0x0507, …, 0x0517 and 0x0522 only; `out/pad/xbox-bt-evtest.txt`, `shuppatsu pad monitor`):

| Input | Kernel code (range) | gilrs without a mapping |
|---|---|---|
| Left stick | ABS_X / ABS_Y (0..65535) | `LeftStickX/Y` |
| Right stick | ABS_Z / ABS_RZ (0..65535, rest ~34354 / 33319) | `LeftZ` / `RightZ` (Y not flipped) |
| LT / RT | ABS_BRAKE / ABS_GAS (0..1023) | unnamed raw axes, −1 at rest |
| LB / RB | BTN_TL / BTN_TR | `LeftTrigger` / `RightTrigger` |
| X / Y | BTN_NORTH / BTN_WEST (legacy BTN_X / BTN_Y) | `North` / `West`: swapped |
| D-pad | ABS_HAT0X / HAT0Y | `DPadX/Y` |
| (listed, never fire) | BTN_TL2 / BTN_TR2 | `LeftTrigger2` / `RightTrigger2` |

So the reading is robust to the backends: a trigger's travel is the most of the named analog
`LeftTrigger2`/`RightTrigger2` (an SDL mapping, XInput / Windows.Gaming.Input), `LeftZ`/`RightZ`
rescaled from −1..1 when the pad also has a named right stick (Linux xpad without a mapping:
ABS_Z/RZ are the triggers), and the raw ABS_BRAKE/ABS_GAS (Linux only). The right stick is the
named `RightStickX/Y`, else `LeftZ` and −`RightZ`. LB/RB fall back to the raw BTN_TL/BTN_TR.
On Linux, a Microsoft pad without an SDL mapping has X and Y swapped back. Unseen axes count as
at rest. With these, the user's pad reads correctly in a live `pad monitor` run (LT/RT 0..1, right
stick, X = horn, Y = R). What was wrong before: the triggers were read as `is_pressed`
of `LeftTrigger2`/`RightTrigger2`, which on this pad are dead digital codes, and LB/RB step
the "less" directions (power − / brake −), which do nothing at P0/B0, so all four looked dead.

This replaces the older generic mapping, which put horn and cancel on one button because the
binding rows of modes 4–6 share them. B is back in Xbox convention, so the horn moved to X.
The d-pad wins over the stick on its axis. In mode 3 (one handle) the brake directions fold
onto the handle: brake+ goes toward the brake side, brake− toward power.

**Buttons** are OR-ed per tick before the edges are taken, so a button gives one edge while
either device holds it, and the release comes when both let go. The menu cursor pulses are
made again from the merged word, with one hold counter per direction (`hybrid::MenuRepeat`),
so a key and the d-pad held together give one press and one repeat train (§4.2). Tests:
`gamepad::tests::hybrid_buttons_are_ored_before_the_edges`, `hybrid::tests::menu_pulses_once_across_devices`.

**Stepped levers: no double steps.** Each lever direction is one virtual key, held while any
stepped device holds it: the keyboard's key, the pad's d-pad, its stick or its shoulder button
(`input::LeverHolds`, `Keyboard::poll_with`). The repeat rule (press, then frames 9, 12, 15,
…; brake press to EB, repeat to B8) runs on that one counter. Two devices pressed in the same
tick step once, and a second device joining a hold continues it instead of pressing again.
Mode 2's digits and numpad are absolute (a digit holds a notch). The pad steps the handles
with the two-handle rules there, and the digits take the power notch back when the set of
held digits changes. With no pad this is the original's mode 2. Tests:
`gamepad::tests::hybrid_two_devices_never_double_step` and
`gamepad::tests::hybrid_pad_on_the_one_handle_and_direct_modes`.

**Absolute handles: last used wins** (`hybrid::LeverArbiter`). In modes 5/6 the decoder keeps
decoding the handle every tick, gates and EB debounce included. A key or pad step that changes
a notch takes that handle over and records the handle's raw reading as the anchor: Y for the
mascon, X for the brake, Y for both in mode 5, or the learned notch for a combination pad.
The notch then steps from where it was. When the reading moves more than the deadband from
the anchor, the handle takes the notch back and the notch snaps to the handle's decoded
position. The deadband is `HANDLE_DEADBAND` = 50 of ±1000: above a resting pot's jitter and
below the 40–250 units between two calibrated notches. For a combination pad any change in
the learned notch counts. Mode 6's rules stay in force while the handle is in control: EB
still needs the sixth poll after the snap, and outside a gate the handle holds. Mode 5's one
axis hands both notches over together. Station start (0x4332c0) gives both handles back to
the handle at once, matching the analog modes' "the handle stays authoritative". The pause
menu's restore sets the notches, and an owning handle overrides them on the next poll, as in
the original. Tests: `hybrid::tests::last_used_wins_with_deadband_and_snap`,
`handle_keeps_its_debounce_after_the_snap`, `one_axis_hands_over_both_notches`,
`learned_notches_take_over_on_any_change`, `gamepad::tests::hybrid_handle_last_used_wins`.

**Hot-plug.** gilrs connect and disconnect events re-pick the pad at any time. While unplugged
the pad adds nothing. Its buttons release once, with no stale edges (the §10.3 unplug rule),
and a handle holds its notch. Test `gamepad::tests::hybrid_unplug_and_hint_device`.

**Unchanged.** The Shift override has nothing left to do, because the keyboard always counts.
The calibration screen (ADJUSTMENT) and `shuppatsu pad` read the selected device on purpose.
In mode 6 the calibration screen samples the handle decoder's pad as before, and the
`pad` tool forces `hybrid_input` off.

**Hints follow the last device used** (`hybrid::HintTracker`, `glyphs::Hint`):

- A key press switches the hints to the keyboard. A pad button edge, or an axis moved more
  than 0.25 of its range from where it last stood (`HINT_AXIS_DEADBAND`), switches them to the
  pad. Stick noise, drift and a stick resting off centre never flip the hints. Unplugging
  returns them to the keyboard. They start on the pad in modes 4–6 when its pad is connected,
  otherwise on the keyboard. Test `hybrid::tests::hint_device_switches_on_first_input_only`.
- Keyboard: the original's keyboard art, in every mode (the original shows its pad or lever
  art in modes 4–6 whatever is pressed).
- Pad in modes 0–4: Xbox-style glyphs drawn in code (`shuppatsu-render` `sprites::legend`,
  `WidgetKind::Legend`), with no image assets. A, B, X and Y are round buttons in green, red,
  blue and yellow with their letters. LB/RB/LT/RT/Menu/View are rounded keys with their names.
  The d-pad is a cross with the arms in use lit, and the left stick is a ring with "L". All are
  sized from the legend text's cap height (1.75×) and use the bundled font in every language.
- Pad in modes 5/6: the original's lever and controller art. The handles are physical,
  usually a real Densha de GO! controller, and Xbox glyphs would name the wrong buttons.
- Where they appear:
  - **Menu headers** (title, options, controls, port settings and the route
    select, 0x42a820 and 0x436210): the cursor-key, Esc and Enter pictures become the d-pad,
    B and A glyphs in their places, and the 選択 / キャンセル / 決定 labels stay. On the
    route select's train level, the R key becomes Y.
  - **Records**: tbl 0x545 becomes "(A) Next (B) Back to menu".
  - **Name entry**: the 0x486184 art becomes "Select" with the d-pad's ◀ ▶ and "Confirm"
    with A.
  - **Port settings**: the change legend becomes ◀ ▶ Change, (A) Toggle, (B) Back.
  - **Controls page**: in modes 0–4, a panel with the Xbox mapping replaces the mode's
    picture, because the pad works in all of them.
  - **Pause dialogs**: a boxed line over the dialog reads d-pad Select, (A) Confirm,
    (Menu) Resume. The original's dialogs have no legend, so the keyboard adds none either.
- **Japanese.** The glyphs and their layout are the same. The words come from the `[ui]`
  strings of `locales/ja.toml` where the legend is port text (選択, 決定, 再開, the panel
  lines). Where the legend is original art, the keyboard keeps the art, and the pad swaps only
  the key pictures for glyphs and keeps the art labels. The attract "PUSH ENTER KEY" art and
  the "Press START" overlay are left as they are: START is the arcade's word for menu
  confirm.
- Headless shots have no pad. `--hint-device pad|keyboard`, or `SHUPPATSU_HINT_DEVICE`, fixes the
  device. Shots: `out/explain/hybrid_input/` (contact sheet `contact_sheet.png`).

**Needs hardware.** Everything above has been checked with fed samples and headless shots
only. Still to check on real devices: the gilrs button names for an actual Xbox pad (LT/RT
reported as `LeftTrigger2`/`RightTrigger2` past gilrs' press threshold), stick signs per
backend, the deadbands against a real stick and a real lever, and hot-plug timing.

## 11. Vibration (force feedback)

### 11.1 The original

Sources: `input_init_joystick` 0x433d60, `ff_play_jolt` 0x434940 and its callers (objdump and
Ghidra), the eeprom default image. Confidence per line.

**The effect** (0x433d60, **confirmed**, objdump 0x433fa7–0x4340b1):
- The joystick is the first attached one, replaced by the first attached **force-feedback**
  joystick if any (`EnumDevices(…, DIEDFL_ATTACHEDONLY | DIEDFL_FORCEFEEDBACK)`); a match sets
  `g_has_ff` 0x816838. Cooperative level 5 = exclusive | foreground.
- `EnumEffects(enum_first_guid_cb, &guid, DIEFT_RAMPFORCE)` takes the device's first ramp-force
  effect, then `CreateEffect` with this `DIEFFECT` (pointer 0x82979c):

  | Field | Value | Instruction |
  |---|---|---|
  | dwSize | 0x34 | 0x434054 |
  | dwFlags | 0x12 = `DIEFF_OBJECTOFFSETS \| DIEFF_CARTESIAN` | 0x43405c |
  | dwDuration | **100 000 µs** | 0x434064 (imm at 0x434068) |
  | dwSamplePeriod | 0 | 0x43406c |
  | dwGain | 10 000 | 0x434026 |
  | dwTriggerButton / RepeatInterval | `DIEB_NOTRIGGER` / 0 | 0x434070, 0x434078 |
  | cAxes, rgdwAxes | 2: X (offset 0), Y (offset 4) | 0x43407c, 0x434034/0x434038 |
  | rglDirection | {1, 0}: along X | 0x434040, 0x434048 |
  | lpEnvelope | none | 0x43408b |
  | type-specific | `DIRAMPFORCE { lStart = −10 000, lEnd = +10 000 }` (8 bytes) | 0x43404c, 0x434016, 0x434092 |

  So one jolt is a full-scale shove from one side to the other along X in 100 ms.
- No other effect is created, and nothing calls `Stop`, `Unload` or changes the effect
  otherwise; an `atexit` handler (0x433250, registered by the static initialiser 0x433220)
  releases it at exit. **confirmed** (the only other uses of 0x82979c are 0x433d60 and
  0x434940; the 13 calls of 0x433260 / 0x434940 are the wrapper's own and the 12 below:
  0x423cfc, 0x423d5c, 0x423da1, 0x423e01, 0x420523, 0x424562, 0x4245ad, 0x4245de, 0x42462a,
  0x41bb5d, 0x41bd5f, 0x41bdba).

**The option** (menus.md §4, **confirmed**): settings item 2 振動 with 切 / 弱 / 並 / 強
(values 0–3) at eeprom +0x333 (`0x856353`), shown only when `g_has_ff` is set. The default
image (0x467aa0: `00 02 01 02 00`) has **2 = 並 (Mid)**.

**`ff_play_jolt` 0x434940** (**confirmed**, objdump 0x434940–0x4349e6):
1. Returns unless `0x855ff8 & 2` (a stage is running, `Stage_Run`), `0x855ff8 & 0x200` (the
   train is driving), the effect exists and the option is non-zero.
2. Sets `dwGain` from the option: **3333 / 6666 / 10 000** (`mov [esp+0x14], imm32` at
   0x434993, 0x43499d, 0x4349a7), calls `SetParameters(DIEP_GAIN)` and, if that succeeds,
   `Start(1, 0)`. A `Start` while the effect plays restarts it.
3. It reads no arguments. The wrapper 0x433260 passes one on, and the callers' values (`(4, 0)`,
   `(4, 1)`, a shock rating) have no effect: every jolt is the same 100 ms ramp, only the gain
   differs.

**Callers** (every xref to 0x433260 and 0x434940, **confirmed**):

| Where | When | Live? |
|---|---|---|
| train task 0x422c20 (rail joints, 0x423c79–0x423e2b) | each rail-joint click, with the joint sound 0x856d98 (audio-text.md §6.4): up to four per pattern period, two above 80 km/h, only for train types whose joint flag (bit 2) is set | yes |
| turnout clatter task 0x4204d0 (audio-text.md §10.6) | each wheel-set click, with the joint sound: eight per turnout | yes, while driving |
| bonus game's physics task 0x4241d0 | each rail-joint click of the EF63 | dead |
| bonus game task 0x41b810 | the contact, success or failure, and every update after a failed (too hard) coupling | dead |

The bonus game runs with `0x855ff8 & 0x200` clear: `Stage_Run` clears it after the arrival
(0x4080d0, before the bonus check), and the only instructions that set it are 0x4084da (the
driving loop), 0x4096e8 (`Coupling_Run`, the in-cab coupling minigame), 0x40a1c1 (the
red-signal / ATS recovery) and the attract-demo creators 0x40e530 / 0x40e75d (`| 0x204`,
without the stage-running bit 2). **confirmed** (every `or` into 0x855ff8 in the objdump
listing). So the bonus game never vibrates, the attract demos never do, and the in-cab
coupling minigame does through its train's rail joints.

Nothing else vibrates: not the brakes or EB, the ATS, the horn, the obstacle, overruns, the
coupling impact, a buffer stop or a game over. **confirmed** (no other callers).

**Which modes and controllers.** The joystick is acquired in one place only, `Acquire` in
`input_poll_joystick` 0x4341c0 (0x43423c) after a failed `GetDeviceState`, and that poll runs
only in control modes 4–6 (0x4333d0). `Start` on an exclusive device that is not acquired
fails (`DIERR_NOTEXCLUSIVEACQUIRED`), so in keyboard modes 0–3 nothing vibrates although the
option is offered. Losing the window focus unacquires the device (foreground level), which
stops the effect. **likely** (DirectInput's documented behaviour, not measured). Controllers:
any DirectInput joystick whose driver offers a ramp-force effect, such as a force-feedback
stick or wheel, or a pad whose driver maps forces onto rumble motors. The official PC
Densha de GO! controller (gameport, DGOC44) has no force feedback, so the option stays hidden
with it. **likely**.

**Not measured in the original.** Under Wine the jolt needs a joystick with a ramp-force effect
in Wine's DirectInput and a COM shim in the oracle hook (it proxies `DirectInputCreateA` only)
to log `CreateEffect` / `SetParameters` / `Start`. The path is short and read completely, so the
reading above stands; an oracle run stays open.

### 11.2 How often

At speed the joint clicks come in pairs per car-length pattern (period 12–150 m, audio-text.md
§6.4), and a turnout adds eight clicks within a few metres. On the user's data, a scripted run
of stage 0 (3000 ticks, test `sound::tests::jolts_follow_the_clicks_while_driving`) gives 40
joint clicks and 16 turnout clicks while driving: 56 jolts.

### 11.3 Port (shuppatsu)

Implementation: `crates/shuppatsu/src/rumble.rs` (pure: `JoltSpec`, `Rumbler`),
`gamepad::PadSource::set_motors` (the device, through gilrs' force feedback),
`sound::Sound::take_jolts` (the events), `play.rs` / `app.rs` (wiring). Output only: the
engine's simulation is untouched and never reads it.

**Read from the exe:** the duration and the three gains, from the instructions above, with
their opcode bytes checked first (`JoltSpec::read`; test `rumble::tests::spec_from_exe`). An
exe with other code there gets no vibration and a log line, not a failed run.

**Events.** The sound logic already runs the original's rail-joint state machine
(`shuppatsu_audio::TrainSound`) and the turnout clatter (`TurnoutClatter`). `Sound::after_tick`
counts their joint-code requests of the tick and keeps them as jolts while
`Drive::train_driving()` (`0x855ff8 & 0x200`) and not in a demo (no stage-running bit). The
sound option (サウンド オフ) does not matter, as in the original. With no sound device or
`--mute`, a silent sound runs for the jolts when a pad that can vibrate is connected and the
option is not 切.

**The pulse** (port design: a modern pad has two rumble motors and no positional force).
DirectInput's ramp runs from full force one way to full force the other, so its magnitude goes
1 → 0 → 1 in 100 ms. gilrs updates the motors every 50 ms, too coarse to shape that, so the
port plays a flat pulse at the gain:

| 振動 | strong (low-frequency) motor | weak (high-frequency) motor |
|---|---|---|
| 切 Off | 0 | 0 |
| 弱 Low | 0.333 | 0.167 |
| 並 Mid | 0.667 | 0.333 |
| 強 High | 1.0 | 0.5 |

The strong motor carries the knock of the joint; the weak one at half (`rumble::WEAK_SHARE`)
adds an edge, so 弱 is still felt (a heavy motor at a third barely spins up in 100 ms). The
pulse lasts `round(100 ms / 33 ms)` = **3 game ticks**, on the game clock: it starts in the
tick of the click, a click during a pulse restarts it (one `Start`, however many clicks in the
tick), and the level is latched at its start. gilrs' 50 ms force-feedback ticks put ±50 ms on
the edges. Tests: `rumble::tests::*`.

**When it stops.** At once when the run is paused, the window loses the focus (the original's
foreground acquisition), a demo, the ending, the opening or a stage intro runs, or the run is
left; the menus never vibrate (apart from the preview below). Unplugging drops the pad's
effects; a pad plugged in later vibrates from its first jolt. At exit the motors are set to
zero and, if they were running, the game waits 100 ms so the stop reaches the pad (on Linux
the kernel effect also ends by itself 100 ms after gilrs' last renewal). Nothing blocks: the
levels go to gilrs' thread as channel messages, and unchanged levels send nothing. Headless
runs and scripted pads (replays) open no device and never vibrate.

**Which pad, which modes** (port choice). With `hybrid_input` on, the pad that the input
follows vibrates in every control mode, keyboard modes included, as a modern game does; the
original vibrates only in modes 4–6 (§11.1, a side effect of DirectInput's acquisition). With
`hybrid_input` off, only the pad of a selected joystick mode (4–6) vibrates, as in the
original. The pad picked is the first with force feedback, else the first (0x433d60).

**The option.** 振動 is offered while that pad can vibrate (`Controls::ff_supported`, the
port's `g_has_ff`; it follows hot-plugging). Hidden, it reads as 切, and the eeprom keeps its
value. The default is the exe's: **並 (Mid)**. Port addition: moving the cursor on the 振動 page
plays one jolt at the value under the cursor (`App::front_rumble`).

**gilrs.** `Gamepad::is_ff_supported` and two effects per pad (one `Strong`, one `Weak`, full
magnitude, scaled with `set_gain`, played and stopped). Linux (evdev): gilrs counts a pad as
force feedback when it has `FF_SQUARE`, `FF_TRIANGLE`, `FF_SINE` and `FF_GAIN`, which the
kernel's ff-memless adds to every rumble driver (xpad, hid-microsoft, xpadneo); it opens the
node read-write in any case, and its thread uploads an `FF_RUMBLE` effect of 100 ms and plays
it every 50 ms. The user's Xbox Wireless Controller over Bluetooth (045e:0b13, hid-microsoft)
lists `EV_FF` with `FF_RUMBLE`, `FF_PERIODIC`, `FF_SQUARE`, `FF_TRIANGLE`, `FF_SINE` and
`FF_GAIN` (`out/pad/xbox-bt-evtest.txt`), and gilrs already opens its node for reading the
pad, so it qualifies. Windows: gilrs' default Windows.Gaming.Input backend sets
`Gamepad.Vibration` (left motor = strong, right = weak; XInput pads), which holds until it is
changed. Cross-checked by clippy for `x86_64-pc-windows-gnu`; not tried on Windows hardware.

**Testing by hand.** `shuppatsu pad rumble` prints the pad, whether gilrs reports force
feedback and, on Linux, each evdev node of the pad with its driver, its `EV_FF` capabilities
(from sysfs) and whether it is writable, then plays the game's jolt at 弱, 並 and 強 and a
one-second pulse at 強. `shuppatsu pad rumble <strong> <weak> [ms]` plays one pulse (levels
0..1, 500 ms by default). gilrs reports device write errors only through the `log` crate,
which the port does not install, so a pulse that cannot be felt has to be checked with the
capabilities and permissions shown.

**Needs hardware.** Feeling it on the user's pad (strength per level, the 3-tick pulse, the
stop on pause and unplug) and on Windows.
