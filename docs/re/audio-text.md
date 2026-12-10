# Audio and text sources — dengo3k.exe (3000-bandai)

Sources: Ghidra decomp in `re/decomp/dengo3k/`, objdump (binutils from the nix store) of
regions that Ghidra did not turn into functions, and hexdumps of `DATA/bgm.rom`, `DATA/effect.rom`,
`DATA/tbl.rom`, `DATA/cg.rom` and `DATA/komachi.dat`. Addresses are VAs (file offset + 0x400000 for
.text/.rdata/.data). Confidence tags: **confirmed** (read from code and/or data bytes), **likely**,
**guess**.

## Function table

| Address | Suggested name | Role | Conf. |
|---|---|---|---|
| 0x42fe40 | `rom_load_whole` | builds `"..\data\" + name`, stats the file, mallocs, freads the whole file | confirmed |
| 0x42fef0 | `rom2_relocate` | turns each ROM2 entry's offset into an absolute pointer (offset + base) | confirmed |
| 0x42ffa0 | `voice_array_ctor` | constructs 10 voice objects (0x20 bytes each) at 0x8169a8 (MFC CEvent pair per voice) | likely |
| 0x430020 | `voice_dtor` | releases the voice's IDirectSoundBuffer | confirmed |
| 0x430090 | `audio_thread_start` | CreateThread(`audio_thread_main`), keeps handle at 0x81699c and thread id at 0x8169a4 | confirmed |
| 0x4300b0 | `audio_thread_stop` | posts WM_QUIT (0x12) to the thread, waits 1000 ms, closes the handle | confirmed |
| 0x430100 | `snd_post_play(code)` | PostThreadMessage 0x464; ignored while paused (0x816998) or audio is off (0x816ae8==0) | confirmed |
| 0x430130 | `snd_post_release(code)` | message 0x465 | confirmed |
| 0x430160 | `snd_post_stop_all()` | message 0x466 | confirmed |
| 0x430180 | `snd_post_pitch(code, p)` | message 0x467 | confirmed |
| 0x4301b0 | `snd_post_volume(code, v)` | message 0x468 | confirmed |
| 0x4301e0 | `snd_post_pause(on)` | sets the pause flag 0x816998, message 0x469 | confirmed |
| 0x430210 | `snd_seq_tick_frame` | if not paused, calls `snd_seq_tick` **twice** | confirmed |
| 0x430230 | `audio_thread_main` | loads ROMs, sets up DirectSound and buffers, runs the event/message loop | confirmed |
| 0x430720 | `voice_play` | handler for 0x464 | confirmed |
| 0x4307f0 | `voice_find(code)` | finds the slot that is already playing `code` | confirmed |
| 0x430820 | `voice_alloc(code)` | finds a free slot: SE uses slots 0–7, BGM uses 8–9 | confirmed |
| 0x430870 | `voice_release` | handler for 0x465 (jumps to the release tail or stops) | confirmed |
| 0x430920 | `voice_stop_all` | handler for 0x466 | confirmed |
| 0x430960 | `voice_set_pitch` | handler for 0x467 → SetFrequency | confirmed |
| 0x4309b0 | `voice_set_volume` | handler for 0x468 → SetVolume | confirmed |
| 0x430a00 | `voice_pause_all` | handler for 0x469 (Stop, or Play-looping, on every active voice) | confirmed |
| 0x430a40 | `voice_fill_half(slot, which)` | streaming refill of half a buffer (SE: 0x1000 bytes, BGM: 0x8000 bytes) | confirmed |
| 0x430da0 | `snd_volume_mb(code, v)` | volume parameter → DirectSound millibels (see below) | confirmed (from disassembly) |
| 0x430e00 | `snd_pitch_hz(code, p)` | pitch parameter → Hz | confirmed |
| 0x430e50 | `snd_free_roms` | frees the bgm/effect pointers | confirmed |
| 0x42ff20 / 0x42ff30 | `snd_play_w` / `snd_volume_w` | thin wrappers | confirmed |
| 0x41fd50 | `snd_seq_init` | clears the 4 sequence slots | confirmed |
| 0x41fda0 | `snd_request(code)` | if `code & 0x1000` → start sequence `code & 0xfff`, else `snd_post_play` | confirmed |
| 0x41fdd0 | `snd_seq_start_table(id)` | copies sequence `id` from the pointer table 0x486190 into a free slot | confirmed |
| 0x41fea0 | `snd_seq_start_list(list)` | same, but from a caller-built list | confirmed |
| 0x41ff60 | `snd_seq_tick` | advances the sequence slots (see below) | confirmed |
| 0x4206b0 | `snd_seq_clear` | marks every sequence slot free | confirmed |
| 0x420630 / 0x420650 / 0x420660 | release / release / stop-all wrappers | | confirmed |
| 0x41ffe0 | `voice_call_pair(a, b)` | 2-phrase voice call built from the table at 0x46c368 | confirmed |
| 0x420180 | `voice_call_prefix_speed(prefix, kmh)` | "prefix + speed" call (e.g. speed limit): kmh/5 picks code 0xae..0xcd (§5) | confirmed |
| 0x420040 | `voice_call_station(mode, name)` | course event 2 announcement from the pair table's second block (§10.4) | confirmed |
| 0x420320 | `voice_call_signal(prefix, kind, word)` | signal call-out, up to three phrases (§10.3) | confirmed |
| 0x420470 / 0x420440 | `snd_play_timed(code, n)` + task | course event 13: play, release `n` updates later | confirmed |
| 0x4205c0 / 0x4204d0 | `turnout_clatter_create(v)` + task | three wheel sets clicking over a turnout (§10.6) | confirmed |
| 0x410cb0 / 0x411080 | `NaviAnim(n)` + task | navigator animation; requests its sound at a fixed frame (§10.7) | confirmed |
| 0x4158b0 / 0x4159c0 | `TimeUp_Show` + task | time-up popup: buzzer 0x11 and the advice voice (§10.8) | confirmed |
| 0x40ddb0 | `timeup_advice(&sprite, &voice)` | advice by the last statistic category `0x856d84` | confirmed |
| 0x4229c0 | `train_task_create` | creates the player-train task; picks the running-noise mode by train type; posts the motor's base pitch | confirmed |
| 0x422c20 | `train_task_update` (not a Ghidra function) | per-tick train update; horn, brake air, motor/running-noise pitch and volume, rail joints, squeal (0x4234eb–0x423eb0, §6) | confirmed (objdump) |
| 0x424070 | `train_task_sound_reset` (label) | resets code 9 to vol 0x7f and the motor code to its base pitch | confirmed |
| 0x407c10 | `track_probe_tick` | gradient, and the track-class ambient sounds 0x2c/0x2e/0x29 (§6.6) | confirmed (objdump) |
| 0x40d040 | `stage_setup` | copies the stage's motor/joint/horn codes from 0x459e38/0x459e60/0x459e88 | confirmed |
| 0x42b700 | `parse_options` | command-line `-opt` / `/opt` and `..\bin\dengo3k.ini` [default] → bit flags in 0x816840 | confirmed |
| 0x428db0 | `movie_open_amstream` | DirectShow AMMultiMediaStream (video into DDraw + primary audio to the default renderer) | confirmed |
| 0x430ec0 | `gfx2d_load` | loads `tbl.rom` (tilemaps) and `cg.rom` (16×16 tiles) | confirmed |
| 0x430fb0 | `gfx2d_draw_sprites` | software-blits 207 tilemap "sprites" into the 16-bit back buffer | confirmed |
| 0x431e70 | `gfx2d_free` | | confirmed |
| 0x431880 | `spr_set_pos(slot, x, y)` | | confirmed |
| 0x4318a0 | `spr_set_palette(slot, pal)` | | confirmed |
| 0x4318c0 | `spr_set_map(slot, tbl_index)` | -1 hides the slot | confirmed |
| 0x4318f0 | `spr_set_map_rect(slot, rec)` | map index plus a sub-rectangle | confirmed |
| 0x431920 | `spr_set_map_pal(slot, idx, pal)` | | confirmed |
| 0x425dc0 | `dbg_print(str, x, y, hl)` | **empty stub; returns 0** (arcade test-mode text printer, compiled out) | confirmed |
| 0x4376b4 / 0x4376d9 | MFC `CDC::ExtTextOut` / `CDC::TabbedTextOut` | library code, no direct callers | likely |

## 1. DirectSound setup (0x430230)

- The whole audio system lives on one worker thread, created by `audio_thread_start` 0x430090
  from 0x40e910 (boot) and 0x421cf0. The game thread only posts thread messages (0x464–0x469).
  **confirmed**
- `effect.rom` is loaded whole into the heap (0x42fe40, pointer at 0x816990). `..\data\bgm.rom`
  (string 0x48c1c4) is **memory-mapped** with CreateFileMappingA/MapViewOfFile (pointer at
  0x8169a0). Both ROM2 tables are relocated to absolute pointers (0x42fef0). **confirmed**
  - Minor bug: the cleanup closes the mapping handle twice and never closes the file handle. Harmless.
- `DirectSoundCreate(NULL, …)` (DSOUND ordinal 1). On failure the flag 0x816ae8 = 0 and every
  sound request becomes a no-op. **confirmed**
- `SetCooperativeLevel(hwnd 0x81682c, 1 = DSSCL_NORMAL)` (vtbl +0x18). The primary buffer is never
  created or formatted, so the device default applies. On Win9x DirectSound that is 22.05 kHz 8-bit
  under NORMAL. **confirmed** (the call); **likely** (that the default was the original mix format).
  This is a fidelity footnote, not something to emulate.
- 10 secondary buffers are created up front (`CreateSoundBuffer`, vtbl +0xc). DSBUFFERDESC has
  dwSize 0x14 and flags 0x1a8 = CTRLPOSITIONNOTIFY | CTRLVOLUME | CTRLFREQUENCY | LOCSOFTWARE.
  There is **no CTRLPAN**, so nothing is panned. **confirmed**
  - slots 0–7 (SE): PCM, mono, 22050 Hz, 8-bit; buffer 0x2000 bytes, notifications at 0 and 0x1000.
  - slots 8–9 (BGM): PCM, stereo, 44100 Hz, 16-bit (block 4, 176400 B/s); buffer 0x10000 bytes,
    notifications at 0 and 0x8000.
  - Each buffer is QueryInterfaced for IID 0x47f438 = `{b0210783-89cd-11d0-af08-00a0c925cd16}`
    (IDirectSoundNotify). `SetNotificationPositions(2, …)` gets two events per voice. **confirmed**
- Voice object (10 × 0x20 bytes at 0x8169a8): +0x04 event A (position 0), +0x0c event B (half),
  +0x10 IDirectSoundBuffer*, +0x14 s16 current code (0 = free), +0x18 s32 byte position
  (negative = drain countdown), +0x1c s16 pitch parameter, +0x1e s16 volume parameter. **confirmed**
- Loop: `MsgWaitForMultipleObjects(20 events, …, INFINITE, QS_POSTMESSAGE)`. Event index *i*
  → `voice_fill_half(i>>1, i&1)`. Index 20 means a posted message: it drains the queue, and WM_QUIT
  ends the thread. While the global 0x856356 (low byte) is non-zero, sound messages are dropped.
  **confirmed**

## 2. Streaming / refill (0x430a40)

Every voice, SE included, is streamed through a looping double buffer. Nothing is uploaded whole.
When the event for half *h* fires, the code fills the **other** half (`Lock((h^1)*half, half)`).
`voice_play` primes half 0 by calling `fill(slot, 1)`, then calls `Play(0,0,DSBPLAY_LOOPING)`. **confirmed**

SE refill (half = 0x1000 bytes, silence = 0x80):
1. If pos < 0: pos += 1. If it reaches 0, Stop, rewind and free the slot. Otherwise write silence.
2. Else if pos < loop_end: copy from pos, wrapping to loop_start whenever loop_end is reached,
   until 0x1000 bytes are written. One-shot samples have loop_end = 0, so they skip this branch.
3. Else (tail): copy up to the sample's length. If the end falls inside this half, pad with 0x80 and
   set pos = -2, which gives one more silent half and then the stop.

BGM refill (half = 0x8000 bytes, silence = 0): the same tail logic on the raw data. Only **code
0x19e** (bgm entry 7) loops, wrapping to offset 0. Every other BGM entry plays once. **confirmed**
(the `code == 0x19e` test in the BGM branch of 0x430a40)

`voice_release` (0x430870, "key off"):
- SE with loop_end == 0, or with loop_end == length: Stop now.
- SE with loop_end < length, while pos < loop_end: Stop, set pos = loop_end, refill, Play. The
  release tail (loop_end..length) then plays out. If pos is already past loop_end, it does nothing.
- BGM: Stop now. **confirmed**

Retrigger: playing a code that is already sounding reuses its slot. The slot is stopped and rewound,
then pos = 0, pitch parameter = 0, frequency = native rate, volume parameter = 0x7f. If no slot is
free, the request is dropped silently. There is no priority or voice stealing. **confirmed**

When a voice frees its slot (this matters for the 8-slot limit and for later release/pitch/volume
messages, which look the code up). **confirmed** (0x430720, 0x430a40 control flow), derived from
the fill order:
- The fill for half *k* runs when playback enters half *k−1*. The half that receives the last
  sample sets pos = −2. The next fill writes a silent half (pos = −1). The fill after that,
  which runs when playback *reaches* the silent half, stops and frees the voice. So the silent
  half is never heard, and the voice frees exactly at the end of the half that holds its last
  sample: after `ceil(n / H) · H` streamed samples, where `n` is the number of samples streamed
  since the (re)start and H = 0x1000 (SE, samples) or 0x2000 (BGM, frames). A sample that ends
  exactly on a half boundary gets no extra silent half. An empty sample lasts one half.
- Release-to-tail restarts the buffer (Stop, SetCurrentPosition(0), prime half 0, Play). The
  half alignment therefore restarts at the release point.
- **Guess**: the first notification (offset 0) fires when Play starts, so half 1 is filled in
  time. If it did not, half 1 would hold stale data. Wine's behaviour should be checked with the
  oracle.

Every voice-level message looks the code up across all 10 slots (0x4307f0). Pitch and volume
messages act only when the parameter differs from the cached one (0x430960 / 0x4309b0).
A SetFrequency outside DirectSound's 100–100000 Hz range fails, which leaves the old frequency
(the parameter is still cached). If it fails inside `voice_play`, the voice is never started. No
code reaches either case with the parameters the game sends. **confirmed** (code), **likely**
(no game path reaches it).

## 3. Sample formats

### bgm.rom: ROM2, 18 entries, sound codes 0x197–0x1a8 (index = code − 0x197)
- Raw **signed 16-bit little-endian stereo PCM at 44100 Hz**. There is no header, no compression and
  no ADPCM. The refill code memcpy's bytes straight into a buffer declared as 44.1k/16/2.
  **confirmed** (0x430a40 BGM branch plus the WAVEFORMATEX built in 0x430230). The entropy of 7.6 just reflects CD-quality PCM.
- Every entry size is a multiple of 4. Durations (size/176400): 5.5, 5.8, 4.2, 6.5, 5.7, 4.5, 36.3,
  **138.6 (0x19e, looped)**, 140.4, 42.7, 25.2, 168.5, 4.3, 3.4, 9.7, 7.4, 10.4 (0x1a7, also used as
  a chime inside voice sequences), 8.7 s. **confirmed**
- Table lookup in code: `bgm_base - 0xcb0 + code*8` == entry (code − 0x197). **confirmed**

### effect.rom: ROM2, 407 entries, sound codes 1–0x196 (entry index = code − 1)
- **Correction (confirmed, 0x430a40 / 0x430e00):** the lookup is `*(base + code·8)` on the ROM2 image, whose
  8-byte header (`"ROM2"`, count) precedes the entry table, so code *n* uses entry *n*−1. Code 0 means
  "no sound" (the fill routine returns early). Entry 406 is therefore never played by code. An earlier
  draft of this note said "index = code"; that was off by one.
- Each entry has a 16-byte header of four u32 values: `sample_rate`, `length` (= entry size − 16),
  `loop_start` and `loop_end` (both 0 for a one-shot). After it come the **unsigned 8-bit mono PCM**
  samples. **confirmed** (header read in 0x430870/0x430a40/0x430e00; the `+0x10` data offset;
  0x80 silence; every entry checks out as `size − 16 == length`).
- Rates vary per sample. 295 entries are 10000 Hz (the voice/announcement phrases, codes 0x03f–0x0d3 and
  0x0fe–0x18e, plus 0x195), and the rest include 44100, 17857, 17361, 9000, 19531, 16000, 15625 Hz and others.
  22 entries loop. Example: entry 3 is 44100 Hz, loop 16902–71437. **confirmed** (data)
- Code 0 is never playable, because 0 marks a free slot. **confirmed**
- Reimplementation: decode u8 → (s − 128)/128, then resample each voice in the mixer at
  `snd_pitch_hz`.

## 4. Pitch, volume and mixing

- **Pitch** (0x430e00): `hz = rate * (256 − p) / 256` (signed integer, rounded toward zero), where
  `p` is the 0..127 parameter. A larger p gives a lower pitch, down to about 0.5×. **Code 0x31 is
  inverted** (`p = 127 − p`). BGM codes always return 44100, so the "BGM_TEMPO" test item has no
  effect on PC. **confirmed**
  - 0x31 is the **motor sound of every stage** (table 0x459e38 holds 0x31 twenty times). Thanks to
    the inversion, its pitch rises with the motor parameter: 0.51× at p = 1 and 1.0× at p = 127.
    That settles the "larger p lowers the frequency" puzzle in §6. **confirmed** (data)
- The code-volume table at 0x486b4e covers codes 0..0x1af, of which 0..0x1a8 are used. Code 0 is 0.
  The other values seen are 0x63..0x7c, and the data test checks that all lie in 0x40..0x7f.
  **confirmed** (data)
- **Volume** (0x430da0; Ghidra lost the float maths, so this is from the disassembly at
  0x430da0–0x430df8):
  `g = (tbl[code] / 127) * (v / 127)`, `mB = −10000 − trunc(−10000 * g)`, clamped to [−10000, 0],
  then `IDirectSoundBuffer::SetVolume(mB)`.
  - `tbl[code]` = signed byte at `0x486b4e + 2*code`. It is a per-code "CODE VOLUME" table of 2-byte
    records, and only the low byte is read (the high byte, mostly 0xff/0x01, is never referenced:
    the one access in the exe is the `movsx` of the low byte at 0x430da9, and no pointer into the
    table exists in code or data).
    Typical values are 0x6b–0x7f. Constants: 1/127 at 0x47c8d8 (double), −10000 at 0x47c8d0
    (double). **confirmed**
  - This is **linear in millibels**: v = 64 on a 0x7f code gives about −50 dB. For cpal: amplitude
    = 10^(mB/2000). Keep this curve for arcade fidelity.
- There is no pan, no master or BGM/SE volume at runtime, and no software mixing of its own: each
  voice is a separate DirectSound buffer mixed by DSound. The test-menu strings "MASTER VOL",
  "EFFECT VOL" and "BGM VOL" (0x486274…) belong to the arcade test mode, which is stubbed (see §7).
  **likely**
- At most 8 simultaneous SE voices and 2 BGM voices. **confirmed**
- Pause (0x4301e0): Stop on every active buffer; un-pause calls Play(LOOPING) again. **confirmed**
- The INI/command-line option `nosound` is bit 9 of 0x816840 (table 0x47c7a0, index 9). It is
  **unused**: only the parser (0x42b763 / 0x42b7c5) writes 0x816840, and its readers test bits
  0x8, 0x18, 0x20, 0x400, 0x800, 0x10000, 0x100000 and 0x200000, never 0x200. **confirmed**
  (whole-exe disassembly)

## 5. Sequences (chained phrases: announcements, signal calls)

- `snd_request(code | 0x1000)` (0x41fda0) starts a **sequence** instead of a single sound.
  There are 4 sequence slots at 0x84fb00, each 0x38 bytes: s16 step, s16 counter, then up to 12
  (code, delay) s16 pairs, terminated by (−1, −1). **confirmed**
- The sequence pointer table is at **0x486190** (47 entries, 0x00–0x2e); the lists live at
  0x46bfe8–0x46c360. Examples: seq 0x13 = {0x149/100, 0x14a/130, 0x14e/144, 0x14f/112,
  0x150/62, 0x111/40, 0x108/40, 0x112/0}. Seqs 0x19–0x23 start with BGM code 0x1a7 (chime,
  delay 420) followed by 10 kHz voice phrases (0x16e…0x18f). These are the in-train
  announcements. **confirmed** (data); **likely** (that they are announcements)
- Tick (0x41ff60): for each active slot, once `counter >= steps[step].delay` it moves to step+1,
  resets the counter and plays that step's code, unless its delay is −1, which ends the sequence.
  The counter is incremented on every call. The step-0 sound is played when the sequence starts.
  `snd_seq_tick` runs twice per call of 0x430210, which is called once per frame-pump from 0x42a130.
  So the delay units are half-frames. **confirmed** (the logic). PumpMessages 0x42a130 runs once
  per `Task_Tick` (0x4253c0), and `Task_Tick` runs once per 33 ms timer tick, so one unit is
  16.5 ms (≈ 60.6 units/s). **confirmed** (oracle, 2026-12-06: `seq0_step` / `seq0_counter`,
  slot 0 at 0x84fb00, logged every `Task_Tick` of `idle1`. The counter rises by exactly 2 per
  tick on all 800 rows without a step change, and the sequences with step-0 delays 34, 72 and
  120 end on the tick after the counter reads 34, 72 and 120, i.e. after delay + 1 sequencer
  ticks as below. Wall-clock time follows the 33 ms tick, so it stretches when the game drops
  ticks.)
- Exact timing (0x41ff60). The counter is compared *before* it is incremented, and reset to 0 on
  advance. So the first phrase change comes **delay₀ + 1** sequencer ticks after the start, and
  every later change after **max(delayₖ, 1)** ticks. The sequence ends on the tick where the step
  being entered has delay −1, and that step's code is *not* played. The step-0 sound goes through
  `snd_request`, so a step-0 code with 0x1000 set chains into another sequence; this is bounded
  by the 4 slots. Later steps use the plain play path. While the enable flag 0x84faf8 is 0
  (cleared by the stage flow 0x4080d0 around result screens, and by 0x4253c0/0x419510), starts
  are ignored and running sequences are dropped on their next tick. **confirmed**
- The sequence table has exactly 47 pointers: the string "SOUND VOLUME" follows at 0x48624c.
  Every list holds valid codes 1..0x1a8, and the data test checks them. **confirmed** (data)
- Callers also build sequences on the fly:
  - `voice_call_pair(first, second)` (0x41ffe0) plays pair `second` of the table at 0x46c368 and
    then pair `first`. The table holds **180** (code, delay) entries and ends at 0x46c638, where
    the code is 0. Entries 0–4 and 90–94 are suffix phrases (0xc1, 0xc0, 0xbf, 0xbd, 0xbc, all
    with delay 0). The rest are station-name phrases with their lengths. 0x40c4e0 calls it with a
    per-station index as `second` and 2 or 3 as `first`, which gives "<station> + suffix".
    **confirmed** (code, data); **likely** (the meaning)
  - `voice_call_prefix_speed(prefix, kmh)` (0x420180). The table is built on the stack: 7
    (code, delay) prefixes `(0xc2,0x22) (0xa8,0x28) (0xa9,0x24) (0xaa,0x26) (0xab,0x26)
    (0xc1,0x22) (0xc3,−1)`, followed by the speed phrases. The speed phrase is element
    `12 + min(kmh/5, 26)`, so it overlaps the last prefix: kmh 0–4 → 0xc3, 5–9 → none (−1),
    10–79 → 0xae..0xbb and 80–129 → 0xc4..0xcd (one phrase per 5 km/h), ≥ 130 → none. With no speed phrase
    only the prefix plays (via `snd_request`). Otherwise the sequence is
    `{prefix, prefix_delay}, {speed, 0}`. All callers (0x40acd0, 0x40b4a0) pass prefix 0, i.e.
    0xc2, and 0 for "limit lifted", so this is the speed-limit call, not a signal-aspect call.
    **confirmed** (code); **likely** (the meaning)
- So all spoken text (announcements, the driver's signal and speed calls) is **pre-recorded 10 kHz
  audio** in effect.rom, chained by code. There is nothing to translate in data except optional
  subtitles, which would have to be keyed by sequence/code ID.

## 6. Train sounds (motor, running noise, joints, horn, ambient)

Read from `train_task_update` 0x422c20 (sound part 0x4234eb–0x423eb0, objdump; Ghidra loses every
`__ftol` argument here) and from 0x407c10. Float maths runs at x87 53-bit precision (physics.md §2).
`v` is the new speed task+0x3c (m/s), `v₀` the previous tick's speed 0x857234, `fade` the
traction fade task+0x38, and `kmh` the f32 store `[esp+0x14] = v·3.6`. **confirmed** unless noted.

### 6.1 Per-stage codes and per-type settings
- 0x40d040 copies three per-stage i16 codes: motor **0x8570b6 = 0x459e38[stage]** (0x31 for all
  20 stages), rail joint **0x856d98 = 0x459e60[stage]** (0x32 for all), and horn
  **0x8570a2 = 0x459e88[stage]**: 8 8 8 4 4 4 4 **0x1a3** 4 4 6 6 4 4 4 4 4 8 8 8. The motor's base
  pitch is 0x45adb0[stage] (1 everywhere). This answers the old "struct copy" question.
  **confirmed** (code + data)
- 0x4229c0 sets the running-noise mode task+0x96 from the train type: type 9 → 1; types 2, 3, 6, 8 →
  3; types 4, 5 → 2; otherwise 0. These are code immediates. It also latches two flags from the
  rail-joint row of the type at creation (0x471f9c + 0x20·type): bit 0 → 0x84c430 (brake-air
  sounds) and bit 1 → 0x84c400 (flange squeal, departure sound). Bit 2 (rail joints) is read live,
  each tick, from the *current* type.

### 6.2 Segment start, stop and reset
- Segment start (0x4080d0): `play 9; pitch(9, 0x7f); volume(9, 1); play motor; pitch(motor, base)`.
  If 0x857230 > 0 and 0x857210 < 3 it also plays 0x28 with pitch 0x857230/2 (rain or slippery
  rail; game rules, not part of the train task).
- Reset hook 0x424070: `volume(9, 0x7f); pitch(motor, base)`.
- Not driving (flag 0x200 clear): release 0x1c, and zero the squeal counter task+0x84 and the joint
  state task+0x80.
- Driving with `v ≤ 0`: release 0x1c; noise volume/pitch parameters = 1 / 0x7f; then
  `volume(9, 1); pitch(9, 0x7f); pitch(motor, base)`.

### 6.3 Moving: motor and running noise (code 9)
1. Noise volume `nv` (task+0x92) steps ±1 toward `clamp(v₀·32·fade, 1, 127)`.
2. Motor pitch (task+0x90) = `clamp(trunc(X·k·fade·127), 1, 127)`, where `X` = task+0x30 =
   f32(`v₀·3.6·34.6597·1.149425287`) (0x459420, 0x472638, 0x472630). Here and in `T` below
   the km/h come from `v₀`, the global speed 0x857234 still holding the speed from before this
   tick's integration (task+0x3c has the new `v`). **confirmed** (oracle v29b-movie: with these
   and the stage clock as the train task finds it (the slow step), the motor and noise pitch of
   every compared row in the attract demos and in a stage-7 run match exactly). `k` = 0.0005 (0x472660) in
   mode 2 and 1/3000 (0x472698) otherwise. With code 0x31's inversion the motor plays at
   `rate·(129 + p)/256`, so it rises from 0.51× at rest to 1.0× at about 75 km/h (mode 0, full
   fade).
3. Noise pitch `np` (task+0x94) uses a target `T(d) = 128 − kmh/(top·d)·fade·127`, where top is the
   P5 speed of the current type (0x471aec), and a "slow step" divisor
   `D = 1 − trunc(rate)` (as i16), tested against the stage clock 0x8570b0 as the train task
   finds it: already advanced in a stage (the loop body runs before `Task_Tick`), the last
   tick's in an attract demo (the demo task 0x40e630 advances it after the train task)
   **confirmed** (v30-s7, v29b-movie):
   - **mode 0**: T(1.4) clamped to [1, 127], with rate = `v·(−0.1176470588)` (0x472678). If
     `stage_tick % D == 0` and np > T: np −1. If np > T and |T − np| > 32 (0x472670): np −1. If
     np < T: np +1. Then the coast step below.
   - **mode 1** (type 9): T = 127 while `v₀ < 8.889` m/s (0x472668), else T(1.4) clamped, with
     rate = `v₀·(−0.1176…)`. Slow step and +1 as in mode 0. Then, if decelerating
     (`v₀ > v`), `v₀ < 5.556` (0x469830) and the brake ≠ 0: np 0x7f → 0x20, then np 0x20 → 0x1f
     (so 0x7f becomes 0x1f), and nv +1 while below `clamp(v₀·30·fade, 1, 127)` (0x458b90). There
     is no coast step in that case. Otherwise the "> 32 above" step and the coast step.
   - **mode 2** (types 4, 5): if `v₀ ≤ 5` (0x4594f8) and accelerating, T = 120 (0x458b00); if
     also `trunc(v₀·3.6)` is 9 or 17, np = 0x78. Otherwise T = T(1.2) (0x457720). If accelerating,
     T = min(T, 80) (0x472658) **without** a lower clamp; else T is clamped to [1, 127].
     rate = `v·(−0.25)` (0x472650). Slow step, > 32 step, +1. Then, with power last tick
     (task+0x60 ≠ 0), nv = max(nv, 0x70); without power, the coast step.
   - **mode 3**: np = 0x7f.
   - **coast step** (power last tick = 0): np +3 if np < 0x70; nv −5 if nv > 0x40.
4. Post `volume(9, nv)` (twice, through 0x4301b0 and its wrapper; the second is a cached no-op),
   then `pitch(9, np)` and `pitch(motor, motor_p)`.

### 6.4 Rail joints, squeal, departure, brake air, horn
- Rail joints (0x423c79): `row = 0x8570c2 ≠ 0 ? 20 : type` (stage 6 sets an even value; the port
  tested bit 0 until 2026-12-06), `phase = trunc(odometer·10) % period`
  (in 0.1 m). If `phase ≤ click₀` and state = 4, state = 0. If the current type's flag bit 2 is set,
  each of `click₀..click₃` plays the joint code when `phase ≥ clickᵢ` and state = i. The checks
  run in sequence within one tick and advance the state. At `v ≥ 22.2` m/s (80 km/h, 0x472648)
  the first and third clicks advance the state by 2, so only two clicks per period remain.
  Every click also bumps a counter 0x84c3dc and calls 0x433260 (the force-feedback jolt,
  input.md §11). Rows on this disc: period 120/360/1200/1500, clicks e.g. 12/24/94/104.
- Flange squeal (flag 0x84c400, latched at creation and then set / cleared by course events
  18 / 19, 0x40acd0): if `0x84c408 ≥ 2.1` (0x472640) and the counter ≥ 0x50, play 0x19
  and reset. Otherwise count up to 0x51. **Departure**: with the same flag, `v₀ == 0` while moving
  plays 0x30, so it fires on the first moving tick.
- Brake air (flag 0x84c430; any phase): brake-cylinder moving counter task+0x58 == 1 → play 0x14,
  == 0 → release 0x14. Brake notch falling to 0 (`B < B_prev && B == 0`) → play 0x13.
- Horn (start of 0x422c20; skipped while 0x855ff8 & 0x4000). Press edge → play the horn code,
  except that 0x1a3 (a BGM-slot melody horn, stage 7) only plays if task+0x6c > 99, which then
  resets. Release edge → release, except for 0x1a3 and 8. task+0x6c counts every tick. The edges come
  from input bit 0x100 (0x48c42c pressed / 0x48c430 released) or the replay byte.
- Code 0x1c is released here (0x423eb2, 0x423f64, 0x424643) but nothing in a stage starts it
  (open question 6, resolved: the only computed start that can reach it is the unreachable sound
  test).

### 6.5 What the sounds probably are (guess)
0x31 motor whine, 9 running/rail roar, 0x32 joint click, 0x14/0x13 brake air / release, 0x19
flange squeal, 0x30 departure, 4/6/8 horns, 0x1a3 melody horn.

### 6.6 Track-class ambient sounds (0x407c10)
Each tick (before the physics) the class at the points 16 behind, 4 ahead and 24 ahead
(`stages.track_sounds[point & 0x1f]`) goes to 0x857200[3]. On a change, "entered" = new class
(0x8570a8[i]) and "left" = old class (0x857218[i]); both are 0 otherwise.
- Classes 2 / 3 (codes 0x2e / 0x29), probe +4: entered → play; left → release (class 2 also gets
  volume 0x7f); while current → `volume = min(trunc(v₀·3.6 + 64), 127)`.
- Class 1 (code 0x2c), a point sound with distance-based volume and pitch (probably a level
  crossing):
  - entered at +24 → anchor = trunc(odo + 25), state 0, play, pitch 1, volume 1;
  - current at +4 → anchor = trunc(odo), state 1, volume 0x7f;
  - left at +4 → anchor = trunc(odo), state 2. Otherwise, if state = −1, stop here.
  - `d = |anchor − odo|`, `x = clamp(trunc(d)·2)` and `y = clamp(trunc(d))`, where clamp means
    `>127 → 127, ≤0 → 1`. State 0: volume `(−x) & 0x7f`. State 2: pitch `x`, volume
    `(−y) & 0x7f`, and once `anchor − odo < −64`, release, anchor = −1, state = −1.
  - The anchor is an **i16** (0x856d94), so past 32767 m it wraps and the class-1 sound becomes
    inaudible or is released at once. Faithful behaviour (`train.rs` keeps the `i16`). Stages 1
    and 2 run to about 41.8 km, but neither has a class-1 point past 32 767 m (oracle traces
    stage1/2-replay-clear: every class-1 row is below it), and the other traced routes end
    under 21.7 km, so the wrap is never heard in the traced stages. **confirmed** (traces)
  - Segment reset 0x40cf40: anchor = −1, state = 0.

## 7. Text: where Japanese comes from

- **No font rendering in the game.** GDI32 imports only MFC-internal text calls (TextOutA,
  ExtTextOutA, TabbedTextOutA, DrawTextA, GrayStringA). There is **no CreateFont / CreateFontIndirect
  / GetGlyphOutline** import. FUN_004376b4/004376d9 are MFC CDC wrappers with no direct callers.
  **confirmed** (imports); **likely** (unused for game text)
- The arcade **test-mode text printer `dbg_print` 0x425dc0 is an empty stub** (`return 0`). It has
  43 callers, among them the sound test at 0x421180 ("SOUND CODE : %03XH %s"), and they draw nothing on
  PC. **confirmed**
- **All in-game 2D (menus, HUD, station names, messages) is a tile/sprite layer**, the arcade board's
  "FIX/sprite" plane emulated in software. **confirmed** (mechanism); **likely** (covers all visible text)
  - `tbl.rom` (ROM2, 1365 entries) holds **tilemaps**: byte width, byte height (both in 16 px tiles),
    then w×h u16 cell indices into cg.rom (0 = empty). At load, the pixel sizes `w<<4, h<<4` are cached
    at 0x850aa8. **confirmed** (0x430ec0, 0x430fb0)
  - `cg.rom` (u32 count = 0xad12 = 44306, then 44306 u32 offsets, relocated to pointers) holds
    **16×16 8-bit palettised tiles**. Byte 0 is the compression type:
    - `1`: RLE. Control byte c: if `c & 0x80`, copy `(c & 0x7f) + 1` literal pixels; otherwise
      repeat the next byte `c + 1` times. Pixel 0 is transparent (skipped).
    - `2`: LZ. If `c & 0x80`, `(c & 0x7f) + 1` literals; otherwise copy `c + 1` pixels from
      `next_byte + 1` pixels back in the 256-pixel output. Pixel 0 is transparent at blit time.
    **confirmed** (0x430fb0)
  - Palettes: 256 × u32 (xRGB) per palette at 0x829d60 + pal*0x400, converted to RGB555 or RGB565 to
    match the surface. Colour 0 maps to 1, so black stays opaque. **confirmed**
  - 207 sprite slots of 16 bytes at 0x816f88: y s16, x s16, src col/row s8, w/h s8 (sub-rect of the
    map), palette u8, layer u8 (0..3, drawn 3→0), tbl index s16 (−1 = off). Coordinates are in a
    640×480 space. With flag 0x855ffc & 0x1000 the layer is **centred** on larger modes
    (offset (W−640)/2, (H−480)/2, tables 0x48c1e0/0x48c1f0). That matters for HUD anchoring in
    widescreen. **confirmed**
  - So Japanese menu text, station names, signal/limit captions and so on are **pixels baked into
    cg.rom tiles and composed by tbl.rom maps**. A scan of tbl.rom, cg.rom, the `.COM` route files and
    `tex*.rom` found no Shift-JIS strings, only byte-pattern noise. **likely**
- Japanese strings that *are* in the exe (Shift-JIS, .data):
  - MessageBox/UI: 0x486ed4 "CD-ROM 『%s』 をドライブにセットしてください。" (CD prompt; part of
    the off-limits CD check, not analysed), 0x4870b8 VRAM ≥16 MB / no Voodoo2, 0x487118 "device
    not found", 0x48762c "DirectX 6 or later required", 0x48c148/0x48c17c replay load/save failures.
  - Window title 0x48756c 「電車でＧＯ！２高速編３０００番台」 and registry key 0x4875d0
    `Software\TAITO\電車でGO！２ 高速編 ３０００番台`.
  - Vehicle names 0x484fa4–0x4854f0 (e.g. "485系3000,特急はくたか（ブルー）") and 0x486b44
    "キハ５８系". These are labels for the `modelviewer` debug option. **likely**
  **confirmed** (addresses, from `strings-dengo3k.txt` / Shift-JIS scan)
- **Translation implications:** none of the gameplay text can be pulled from data as strings. For
  English we either (a) replace or overlay specific tilemaps (tbl index → translated string drawn by
  our fontdue renderer at the same rect), keyed by tbl.rom index, which needs a catalogue of which
  maps contain text, or (b) ship translated replacement images, which is not allowed in the repo
  because they would be derived from game data. (a) fits the project rules: `locales/en.toml`
  maps `tbl.<index>` → text, and the renderer suppresses the original tiles when a translation
  exists. Voice stays Japanese; optional subtitles are keyed by sequence/code ID. Exe-resident
  error strings just become our own locale strings.

## 8. komachi.dat (intro movie)

MPEG-1 system stream: pack 0x1ba, video stream 0xe0 and **MPEG audio stream 0xc0** (both seen in the first 2 MB).
Played by 0x428db0 through DirectShow `AMMultiMediaStream`: AddMediaStream(DDraw, primary video) and
AddMediaStream(NULL, MSPID_PrimaryAudio, AMMSF_ADDDEFAULTRENDERER). The audio goes straight to the
system renderer and does not pass through the DSound voices. **confirmed** (imports and stream ids). The
port decodes it with its own MPEG-1 video and Layer II decoders and plays the soundtrack as a
PCM stream in the mixer (decision D2, movie.md).

## 9. Reimplementation (`crates/shuppatsu-audio`)

- **No CD audio.** The disc has three Mode 1 data tracks and no CD-DA (recon.md §1), so all music
  comes from `bgm.rom`. `SoundBank::load` reads `effect.rom` and `bgm.rom` (117 MB) into memory
  once. The original memory-maps `bgm.rom`; there is no mmap dependency, so we read it.
- `SoundTables::from_exe` reads the code volumes, the 47 sequences, the 180 call pairs, the per-stage
  motor, joint and horn codes and base pitch, and the 21 rail-joint rows from the user's exe. Only
  addresses and the counts above are hardcoded, plus the 0x420180 prefix/speed phrase list and
  the type → noise-mode map, both of which are code immediates.
- `Mixer` (audio thread, pure) implements §1, §2 and §4: slots, retrigger, no stealing, loops and
  release tails, the half-buffer free rule, the cached pitch and volume parameters, the
  millibel volume curve and pause. Mono effects go to both channels at full level. The output is
  f32 stereo at the device rate, resampled per voice at `pitch_hz`, with linear interpolation
  by default.
  - Enhancements, each a `MixerConfig` field: `master_volume` (≠ 1; the setting `master_volume` in per cent), `smooth_volume` (the setting, ramps
    volume changes over 5 ms; arcade = off), `voice_ducking` (the setting: while a 10 kHz
    effect, i.e. speech, plays, the rest of the mix is 5 dB lower, down in 30 ms, back up over
    0.5 s; arcade = off), `interpolation` (`Nearest` / `Linear` / `Sinc`,
    the setting `audio_resampler`). Which of nearest and linear sounds closest to Win9x
    DirectSound software mixing is unknown (open question 8); `Sinc` is an enhancement: a 32-tap
    Kaiser-windowed sinc (β 8, cutoff 0.9 of the band kept, 256 phases blended linearly; images
    and aliases below −70 dB), its cutoff scaled by 2^(−k/4) when a voice plays faster than the
    output rate, reading across loop seams and zero-padded at the ends of one-shots
    (`shuppatsu-audio/src/sinc.rs`). With no rate change (step exactly 1) it passes the samples through.
    Cost at 48 kHz with 10 voices, release build: nearest 0.3 %, linear 0.6 %, sinc 1.5 % of one
    core. The original also mixed into a 22.05 kHz primary (§1), which none of the modes imitate.
  - Out-of-range frequencies at play time are clamped instead of leaving a stuck silent voice (§2).
    No code path in the game hits this.
- `SoundSystem` (game thread) implements `snd_request`, the post functions with their pause and
  enable gating, the 4-slot sequencer (`frame()` once per 33 ms tick = two sequencer ticks),
  `call_pair`, `call_prefix_speed`, `call_signal` (0x420320) and `call_station` (0x420040). It
  produces `Command`s.
- `TrainSound::tick(&TrainTick)` implements §6.1–6.4, `AmbientSound::tick` §6.6 and
  `TurnoutClatter` §10.6. All are deterministic and covered by unit tests built from the
  formulas above. Differential checks against oracle logs of the 0x464–0x469 messages are still
  to do.
- The in-stage mapping of §10 lives in the game crate (`crates/shuppatsu/src/sound.rs` and
  `shuppatsu-audio/src/stage.rs`), because it reads `shuppatsu_engine` state; see §10.10.
- `AudioOutput` (cpal, default device and format, any channel count) owns the stream. It receives
  `Command`s over a channel and applies them at the start of each device buffer.
- `shuppatsu-tools play-sound <code> [--wav out/…]` plays a code or sequence live, or renders it to a WAV.

## 10. In-stage sound events

Everything the stage loop requests besides the train task (§6). Sources: every caller of
0x41fda0 / 0x42ff20 / 0x430100 / 0x420630 / 0x420650 / 0x420660 / 0x41ffe0 / 0x420040 /
0x420180 / 0x420320 / 0x420470 in `re/decomp/dengo3k*/` (the stage-loop ones are listed below;
menus and result screens are in menus.md). All rows are **confirmed** (read from code) unless
marked; none has been checked against an oracle log of messages 0x464–0x469 yet. Meanings of
voice codes are **guesses** from context.

### 10.1 Order within a tick — confirmed

Loop body of 0x4084f5: 0x407c10 (ambient, §6.6), 0x40dad0 (0x40d620 on a pass), 0x409fc0,
0x40acd0 (course events), 0x40b4a0 (limit list), 0x40b780 (enforcement), 0x40c010 (signals),
0x40c4e0 (approach, EB, ATS, rain), then 0x40a0a0 (stopped train) or the game over. Then
`Task_Tick`: the train task 0x422c20, then the task lists (turnout clatter / timed release in
0x84c180, HUD tasks in list 3: navigator, departure task, `Hud_Update`, time-up), then
PumpMessages (sequencer, two steps). The reimplementation keeps this order:
`StageSound::loop_part`, `TrainSound::tick`, `StageSound::task_part`, `SoundSystem::frame`.

### 10.2 Rule events → sounds

| Trigger (engine) | Call | Site | Conf. |
|---|---|---|---|
| Overspeed message (limit or signal) | request 0x11 (before the message) | 0x40b780 | confirmed |
| False start (kind 9, pre-departure loop) | request 0x11 (after the message) | 0x4080d0 | confirmed |
| On-time pass (kind 13) | request 0xbc | 0x40d620 | confirmed |
| ATS state 1 (`AtsBell`) | request 0xb | 0x40c4e0 | confirmed |
| ATS acknowledged | release 0xb; chime start = clock | 0x40c4e0 | confirmed |
| Chime active | request 0xd when `(clock − start) % 32 == 0` (clock before this tick's ++) | 0x40c4e0 | confirmed |
| Next sighting / repeater with the chime active | release 0xd | 0x40c010 | confirmed |
| Course 8 obstacle (`ObstacleStop`) | request 0xb, `NaviAnim(0)` (no sound) | 0x40acd0, 0x40c4e0 | confirmed |
| Red-signal / ATS recovery start (`SignalsReset`) | release 0xb | 0x40a0a0 | confirmed |
| Recovery end (red / ATS and obstacle) | request 0x97 after the hold's last `Task_Tick` | 0x40a0a0 | confirmed |
| Game over | stop all (0x420660), then 20 `Task_Tick`s | 0x40857b | confirmed |
| Passing time 1–5 s away (next station passed) | request 0x15, twice per tick (Clock_Draw runs for both clocks and tests globals) | 0x417140 | confirmed |
| Remaining-time transfer ±1 s | request 0x26 / 0x27 | 0x40ff20 | confirmed |
| EB penalty, 40-tick branch | `NaviAnim(0x45addc[stage])` (the every-4th branch has none) | 0x40c4e0 | confirmed |
| EB in the approach for 20 ticks, not penalised, ATS idle | same animation, re-requested every tick while the condition holds (blocked while one runs) | 0x40c4e0 | confirmed |
| Approach state → 4 (overrun by 20 m) | `NaviAnim(0x45ade0[stage][clock & 1])` | 0x40c4e0 | confirmed |
| Notch slam (stat 11 += 2) | `NaviAnim(0x45adde[stage])` unless 0x855ff8 & 0x410 | 0x422c20 | confirmed |

The clock freeze 0x856c6c (90 ticks after a pass) also silences the countdown, since the test
sits in the clock drawing that `Hud_Update` skips. **confirmed**

### 10.3 Signal call-outs (0x40c010) — confirmed

Only for a sighting whose `Signal_Show` created a task (return 1), and for every repeater
(that path ignores the return value). Mode `m` of block `k` (after the decrement): stage 4:
k ∈ {0, 6, 9} → 2, {2, 7, 10} → 1; other stages: 0 → 2, 2 → 1; else 0. "Passing route" =
stages 0–2 and 17–19; `stops` = 0x856d74.

* Aspect a ≠ 0: m = 0 → request `{0xa8, 0xa8, 0xa9, 0xaa, 0xd2}[a]`; passing route and the target
  is passed → `0x420320(3, m, a)`; else `0x420320(0, m, a)`.
* Green, k < 8: m = 0, or (passing route and stops), or (other routes and stage ≠ 4) → request
  `T[k + 10·variant]` with T = `0x97 0x99 0x99 0x1005..0x100b` (variants 0, 2) and 0xbe ×10
  (variant 1; `0x8570c2` ≥ 3 would read past the table); otherwise `0x420320(3 or 0, m, 0)`.
  Sequences 5–0xb start with phrases 0x9b..: "第 n 閉塞 進行" (**likely**, from the phrase order
  seen in a stage-0 run).
* Green, k ≥ 8: m ≠ 0 → `0x420320(0, m, 0)`; else 0xbe (variant 1) or 0x98.
* Repeater (0x856fb4 > 0, ATS ≤ 3): `0x420320(m', 0, w)` with m' the mode of the block before the
  increment, w = 5 (variant 1, green; m' forced to 0), 6 (restrictive), 0 (green, other variants).

`0x420320(p, kind, word)` builds up to three phrases (each skipped when out of range):
p 1..3 → (0xc1, 30) / (0xc0, 36) / (0xd4, 30); kind 0..2 → (0xd1, 30) 閉塞 / (0xc1, 30) 場内 /
(0xc0, 36) 出発; word 0..6 → 0xa7 0xa8 0xa9 0xaa 0xd2 0xbe 0xc2 with delay 0x1c.
Correction (**confirmed**, by the call structure and a local transcription of the clips): kind 0
(0xd1) is reached only by the repeater call (sightings always pass kind 1 or 2), and 0xd1 is
中継 (repeater), not 閉塞; the repeater's `p` names the repeated signal. Prefix 3 (0xd4) is
本線 (main line). Meanings used for subtitles: localisation.md,
"Subtitles".

### 10.4 Limits, announcements, course events — confirmed

* Limit kind 4 (none in force, 0x40acd0 and 0x40b4a0 alike): stages 0–2 request 0xc2 only,
  others `0x420180(0, km/h)`. Kind 5 (one in force): `0x420180(0, km/h)` on stages ≥ 3, silent
  on 0–2. Kind 6: `0x420180(0, 0)` ("limit lifted") when 0x856d24 = 1; 0x856d24 is set by every
  `Sign_Show` that creates a sign (0x411a00), and kind 6 shows its own 制限解除 sign just
  before, so it always plays.
* Approach announcement: HUD state 0x856d68 goes 0 → 1 when the leg distance 0x84c40c reaches
  50 m (f32 at 0x4594c8), 1 → 2 at rounded distance ≤ f5 + 150, where it calls
  `0x41ffe0(stops ? 3 : 2, name)` = pair `name`, then pair 3 or 2. `name` = `0x856d58[station + 1]`,
  0x856d58 being the stage's station-name id list 0x4860bc[stage] (the HUD plate ids). Reset by
  0x40cf40 and 0x40d620.
* 0x84c40c is the distance run since the segment start or the last passed station (train task:
  += v/30; reset by 0x40cf40, 0x40d620 and the train-task reset); 0x40c4e0 adds 2.5 when its
  truncation is 50 or 51, which makes the late/early hints fire once (hud.md open questions 2, 7).
* Course events: 1 → request `a` (codes and sequences, e.g. the in-train announcements
  0x1019–0x1023); 2 → `0x420040(a, 0x856d58[station + 1])`; 7 → request 0xe; 13 →
  `0x420470(a, b)`: request `a`, a task releases it `b` updates later; 18 / 19 → 0x84c400 = 1 / 0
  (flange squeal and departure sound, §6.4); 23 → E3 coupling animation, sequence 0x29 on its
  65th update (6-update delay, frame counter 0x3c); 21 → rain (§10.8).
* `0x420040(mode, name)`: pair `90 + name` (table 0x46c4d0), code c. Mode 1: [chime 0x1a4 (40) if
  c < 0x112], name, name. Modes 0 / 2: [0x1a4 (70) if c < 0x112], "next" (0x111 if c < 0x12d,
  0x147 if c < 0x147, else 0x168; delay 40), name, then name again (mode 0) or the suffix (0x112 /
  0x148 / 0x169, mode 2). Other modes pass an uninitialised list (the port plays nothing).

### 10.5 Departure (0x4124f0, task 0x413370) — confirmed

Segment setup (0x4080d0): train sounds (§6.2), then 0x4124f0 requests **0x2d** (the departure
bell), then rain if the level is > 0 (type < 3). Departure task, counter c, offset o (180 at
station 0 of stages 0–2 / 17–19):

| c | Call |
|---|---|
| 1 | request jingle `0x466be0[stage]` (0xc; 0x1a5 on stages 12–15; 0x1a8 at stage 10 station 7) |
| 0x30 | request 0x1018 (station 0) / 0x16d (others) on stages 0–2, 17–19; 0xd5 elsewhere |
| o + 0x5a, o + 0x82 | stages 13–15: request / release 0x1a6 |
| o + 100 | release the jingle; request 0x23 (red starting signal) |
| o + 200 | release 0xb if the ATS is set; release 0x2d (doors closed) |
| ≥ o + 0xc9 | once moving at ≥ 0.04 m/s: request `{0x97, 0xce, 0xcf, 0xd0, 0xd2}[aspect]` and end |

The task keeps running in the driving loop until the train moves, so the departure voice comes
on the first moving tick, however late. The 0x400 flag (time-up) ends it.

### 10.6 Turnout clatter (0x4205c0 → task 0x4204d0) — confirmed

0x407c10 latches `0x857096` while the point 6 ahead has `flags & 0xe000` = 0x8000 / 0xa000 and
sets 0x856d96 on the rising edge; the train task's moving branch then creates the task with
step = v/30 (double 0x459550). Three wheel sets start at 0, −2.5, −14.5 m; whenever one is ≥ 0
(and has clicked < 3 times) it requests the rail-joint code (and starts the force-feedback jolt, 0x434940; input.md §11) and moves back by 4, 3, 3 m per
click; all advance by the step. The task ends when every set has clicked at least twice, and
then requests 0x2f if 0x84c400 is set and v·3.6 < 40 (0x46c638 = 108, 0x4594b0 = 40).

### 10.7 Navigator animations (`NaviAnim` 0x410cb0, task 0x411080) — confirmed

Per animation n (0..19, stack immediates in 0x410cb0) a frame f and a code: 0 (−2, –),
1 (20, 0x1025), 2 (20, 0xdc), 3 (20, 0xe2), 4 (20, 0x1012), 5 (20, 0xe5), 6 (20, 0x1011),
7 (10, –), 8 (10, 0xd8), 9 (0, 0xd7), 10 (0, 0xd6), 11 (0, 0xd6), 12 (16, 0xda), 13 (4, 0xe0),
14 (30, 0xdd), 15 (36, 0xdc), 16 (3, 0xe2), 17 (0, –), 18 (65, 0xd8), 19 (3, 0xd7). The task
waits 5 updates, then counts frames; the code is requested when the counter equals f, i.e. on
update 6 + f. Frame lists `{tbl, ticks}` end in `{−1, loops}` (20 pointers 0x465e04…0x466214).
`NaviAnim(−1)` and replacement clear +0x3c, which ends the task at its next frame boundary.
While an animation is current (0x856c68) only n = 0 replaces it (and not another 0). Callers in
the stage: §10.2, obstacle `NaviAnim(0)`, cancels at the obstacle recovery, the end of the
arrival branch and 0x4085e0. Per stage the numbers are i16 × 4 at 0x45addc + 8·stage: EB,
notch slam, overrun ×2 (stage 0: 2, 1, 3, 3).

### 10.8 Stops, recoveries, game over — confirmed unless noted

* Arrival accepted (0x40a0a0): stop all; on a forced stop (buffer stop) request 0x1b and the
  voices 0xdc / 0xd6 / 0xe2 / 0xe6 at loop ticks 0 / 15 / 40 / 50 of the 80-tick hold; after the
  pending time drained (0x407ff0) stop all again; clean stop on time / clean stop: play BGM-slot
  jingle 0x199 / 0x198 before the message, released after the 100-tick hold (0x420630); at the
  final station 0x19b (with the 全区間走破 popup, 0x40aaa5, then 120 `Task_Tick`s) after the
  100 / 30-tick hold, if `0x8570ae` is set by then: not at stage 1's stop before its bonus
  section (oracle stage1-voices); at a coupling station after `Coupling_Run` returns, on the
  next row (oracle stage18-voices row 30433; stage2-voices row 45485 after a failed coupling).
  Stage 2's 30 ticks at station 0x17 (0x40aa69) replace the check's branch when `0x8570ae` is
  clear (a successful coupling, the stage goes on; rules.md), they never come before the
  jingle; then `NaviAnim(−1)`.
* Stage-loop exit (0x4085e0): release 0xb if the ATS is set, 0xd if the chime runs,
  `NaviAnim(−1)`, sequencer off (0x84faf8 = 0, so running announcements stop), and, after an
  arrival (stage still active), release 9. The sequencer stays off through the station result
  until the next segment (0x4080d0 sets 0x84faf8 = 1 after 0x40d340).
* Red-signal / ATS recovery: release 0xb at the start; request 0x97 after the last
  `Task_Tick`. Scripted-signal recoveries with a passing train (0x404f10) also play 8
  (tick 40, released at 100) or 1 + 4 (tick 45, 4 released at 100); the engine does not model
  those animations.
* Obstacle recovery: stop all, `NaviAnim(−1)`, two ticks, then 0x41a7b0 (request 0x2c at pitch
  0x10, request 0x1a), rain if level > 1, running noise and motor restarted as at a segment
  start, green signal, 30 ticks, request 0x97. Tick positions: the hold and the green are **confirmed** (rules.md § Obstacle scene); the
  scene's sound requests are **confirmed** by the oracle's voice columns (scene.md §10).
* Rain (0x28, weather type 0x857210 < 3, i.e. stages 5–16 by the switch in 0x40d040):
  started by course event 21 (pitch 0), by 0x40d620 (not inside a tunnel) and at segment start /
  obstacle recovery (pitch = level / 2). Each 0x40c4e0: while on, pitch = level / 2; entering a
  class-3 track (probe +4) releases it, leaving requests it again; while decaying, released when
  the level reaches 1.
* Time-up (0x4158b0, after the 20 game-over ticks; task 0x4159c0, first update in the next
  tick): request 0x11 on update 36, the advice voice on update 56. Voice by `0x856d84` (the
  category of the last 0x40dd60 call, −1 after 0x40dd10), forced to 2 when stat 2 > 1: 0 → 0xef,
  1 → 0xf6 (early accumulator < 1) / 0xf0, 2 → 0xf1, 3 → 0xfb (0x84c3e8 > 0.17) / 0xea, 4 → 0xfc,
  5 → 0xf2, 6 → 0xeb (stat 0 < 1) / 0xf3, 7 → 0xec, 9 → 0xf5, 0xb → 0xfb, else 0xf6. The
  matching sprites 0x3f2..0x3fe are hud.md §3.16.

### 10.8a Attract demo drives (0x40e4b0, 0x40e6e0) — confirmed (code)

The demos (menus.md §2.4) are not the stage loop, so most of §10.2's loop-body sounds never run:

* **Start:** both creators request the running noise 9 (pitch 0x7f, volume 1) and the stage's
  motor `0x8570b6` at its base pitch `0x45adb0[stage]`, the same calls as a segment start in
  0x4080d0 (0x40e4b0 / 0x40e6e0: `0x41fda0(9)`, `0x430180(9, 0x7f)`, `0x4301b0(9, 1)`,
  `0x42ff30(9, 1)`, `0x41fda0(motor)`, `0x430180(motor, …)`). No departure bell (0x4124f0 does
  not run).
* **Per tick:** the route demo's task 0x40e630 calls only 0x40dad0 and 0x40b710; the lesson's
  task 0x40e860 calls 0x40dad0, 0x40acd0, 0x40c010 and 0x40b780. Neither calls 0x407c10
  (ambient), **0x40c4e0** (approach call, ATS bell and chime, rain) or 0x40a0a0 (stopped
  train). The train task 0x422c20, the HUD (clocks, countdown 0x15) and the sequencer run as
  usual, and in the lesson 0x40c010's call-outs play.
* **The ATS chime does not ring.** `0x8570d4` starts at 0 and only 0x4080d0 (leaving the
  pre-departure wait), 0x40a0a0, 0x40c010 and 0x40c4e0 set it to −1, so in a route demo it is
  still 0 (≠ −1). Its test-and-request (`(0x8570b0 − 0x8570d4) % 32 == 0` → `0x41fda0(0xd)`)
  sits only in 0x40c4e0, which the demo tasks never call.

Reimplementation: `TickInfo::demo` (from `Drive::demo_counter`) keeps `StageSound::loop_part`
from running 0x40c4e0's sounds and the stopped-train handler's in a demo; `Sound::start_demo`
starts the running noise and the motor. Bug fixed: the port ran the whole loop body in the
demos, so with `0x8570d4` = 0 the ATS chime 0xd rang every 32 ticks through the route demo,
and the demos had no running noise or motor.

### 10.9 BGM: what plays when — confirmed

There is **no music while driving**. BGM-slot codes (0x197–0x1a8) used around a stage:

| Code | When | Site |
|---|---|---|
| 0x19e (loops) | title / menus / stage select; released when a stage starts (0x420630, then 0x420650 after the fade) | 0x42a1c0, 0x42a460, 0x435490, 0x4080d0 |
| 0x197 | stage intro (5.5 s), started with the caption card; released only on a skip, else it plays out over the departure board (scene.md §9) | 0x408f40, 0x4091a0 |
| 0x1a5 / 0x1a8 / 0xc | departure jingle (0xc is an effect) | 0x413370 |
| 0x1a6 | extra departure jingle, stages 13–15 | 0x413370 |
| 0x1a3 | melody horn (stage 7) | 0x422c20 |
| 0x1a4, 0x1a7 | chimes inside station calls and in-train announcements | 0x420040, sequences 0x19–0x23 |
| 0x199 / 0x198 | clean stop on time / clean stop | 0x40a0a0 |
| 0x19b | all-round clear at the final station | 0x40a0a0 |
| 0x19a | coupling minigame, special endings | 0x4093c0, 0x41b810 |
| 0x19d | ranking name entry | 0x41ebe0 (menus.md) |
| 0x19f, 0x1a1, 0x1a2 | special-ending sequences (stage kind > 3) | 0x404920, 0x402e80, 0x404110 |

Results (0x413d90 / 0x413f30: 0x195 or 0x2d, 0x18 tally loop, 0x16, 0x23, 0x192 / 0x193),
continue and ranking sounds are in menus.md; they belong to the screens.

### 10.10 Reimplementation and approximations

`crates/shuppatsu-audio/src/stage.rs` (`StageSound`) maps the engine's `RuleEvent`s and state
changes (`Snap` before / after each tick) to the calls above; unit tests drive it with a
recording `SoundSystem`, and a data test runs stage 0. Per-stage tables (station-name ids,
departure jingle, navigator numbers and frame lists) are read from the exe; code immediates are
constants with their addresses. Inferred rather than reported by the engine (rules.rs does not
raise them):
* sighting vs. other `Signal_Show` calls: a non-forced `SignalShown` in a driving-loop tick is a
  0x40c010 sighting; a repeater is `0x856fb4` going from > 0 to 0 (missed if course event 14
  arms it and a no-op repeater display consumes it in the same tick);
* limit kind 4 vs 5 from `0x856fc4` before the tick (a second limit event in the same tick sees
  0, as in the original);
* the EB-penalty branch from `0x856d64` before the tick (40 = held branch);
* `0x856d84` from the statistics that rose in a tick (several in one tick: the highest
  category);
* the departure task after the rules stop running it (the voice once moving);
* the approach HUD state, the clock freeze and the navigator tasks are re-modelled here;
* a probe 16 points before the route start reads class 0 (the original reads whatever precedes
  the point array); a turnout edge consumed only when moving is approximated by "moving now".

Every enhancement stays off: the mapping is the original's, including the doubled countdown
request.

### 10.11 Oracle comparison (`shuppatsu-tools trace-sound`)

The hook logs the code each of the sound thread's 10 voices holds after every tick
(`voice0..9`, 0x8169bc + 0x20·i, i16; 0 or −1 free). `trace-sound <trace.csv>` replays the
trace's drive as `trace-replay --drive` does and feeds the stage sounds from it each tick the
way the game does (`shuppatsu_audio::stage::StageDriver`, then the sequencer), recording the
mixer commands per row. A start is a voice whose code changes to a sounding one; each must have
a play command on the same row, and every play command must start a voice or restart a code
that is still sounding. Ends are not compared (a voice frees itself on the sound thread's
clock). `--rows A-B` prints both sides row by row. The test
`trace::sound::tests::oracle_sounds_start_on_the_original_rows` runs every trace with voice
columns.

* **Row attribution — confirmed.** The first step of a sequence (and every direct request)
  shows on the row of the tick that made it. Later steps show one row after the port's
  sequencer tick: the original runs the sequencer from `PumpMessages` (0x42a130 → 0x430210) at
  the start of the next frame, before that tick's logic and the hook, while the game runs it at
  the end of the tick, the same instant between the two ticks. The harness files the
  sequencer's commands under the next row; with that, all 26 later phrases of the hit run
  (0xa7, 0xbd, 0x157–0x169) land exactly.
* Result-screen sounds (0x2d, 0x23, 0x18, screens/result.rs) are the game's screens', not the
  stage's: the engine replay does not compare them, `--log` does (below).
* **`--demo`** replays each attract demo found in the trace (`trace::demo`) with the stage
  sounds, the horn from the demo's own controls.
* **`--log <file>`** compares a whole run of the game instead of an engine replay: the game
  writes every mixer command to `SHUPPATSU_SOUND_LOG` (`global_tick drive_tick` then the
  commands), so the screens are compared too. Drive tick k is the k-th unpaused row from the
  trace's drive start. Commands made between two ticks (the sequencer step and
  `Sfx::PlayBetweenTicks`) carry a `q` and count on the next row, as the original's do.
* **Station result timing — confirmed (oracle, `--log`).** `StationResult_Create` runs from
  the stage coroutine before the next `Task_Tick`, so its opening sound 0x2d shows on the row
  after the tick that created it. The result follows the fifth `Arrived` tick, plus one
  `Task_Tick` when the arrival comes out of the coupling minigame (stage18-voices) and 40
  (`0x425490(0x28)` at 0x4086ef) when stage 6's extra section ends there (0x4086d3: the stage's
  parts sets again, then `0x855ff8 &= ~0x2000000`; stage6-voices: 164 rows from the all-clear
  0x19b to 0x2d, 124 elsewhere).
* **Initial levers — confirmed (oracle).** The drive's first tick sees the levers the route
  select left (P0 and EB after `0x4332c0(0, 9)`), not (0, 0): with (0, 0) the brake release
  0x14 came a row late (stage4-voices row 2696).
* Not compared either: the AI cars' draw-step sounds (0x33, question 18) and port plays for
  which the original had no free voice (question 19).
* Status 2026-12-06, twelve traces (the three stage-12 obstacle runs and stages 1, 2, 4, 6,
  7, 11, 14, 15 and 18 played back from replays, `stage<N>-voices`): every compared start lands
  on the original's row and the port plays nothing extra (`trace::sound::tests::KNOWN` is
  empty).
  With `--log`, the game's whole runs of stages 1, 4, 6, 7, 11, 14, 15 and 18 match every
  start, result screens included; the attract demo in vs-s2 matches 27 of 27; the plain
  ending's 0x19f starts on its first row (`endings_match_the_oracle`).
* Status 2026-12-07 (batch 24): 18 more voice traces, every one matching. Played back from
  port replays, engine replay and `--log`: stage 2 with a clean coupling (the ATC slam
  reactions on leg 0x18), stages 9, 10 and 17, stage 10 at difficulty 2, the failure runs
  (stage 1 derailment, stage 2 failed coupling and dead stop, stage 4 overrun / EB / re-power
  and buffer stop, stage 15 short stop with an idle bonus game and a 60 m overrun) and an
  extra stage-4 run. Hook-driven, engine replay only: continues on stages 4 and 15, full
  stages 12 and 13. Time-outs on stages 1 and 7 also in the game's whole run (continue
  declined, report card, ranking BGM 0x19d), driven with the hook's own script: its ticks
  count from the wait, three ticks before the port's (`tick + 3`; with `+ 4` every start
  after the departure is a row late).
* Status 2026-12-07 (batch 25), from boot: `trace-sound <capture> --log <log> --global` lines
  a headless run of the game (`shuppatsu --shot`, the log then covers the front end and every
  run in app ticks) up with a capture by global tick; the port boots 425 ticks faster.
  - Idle, 15 minutes (v25-idle): logos, opening, title call, four route and four lesson demos
    and the photos, 548 of 548 starts (four 0x33 draw steps not compared). The attract demos
    alone: `trace-sound --demo`, test `oracle_demo_sounds_start_on_the_original_rows`
    (demo-idle-voices).
  - The menu walk of a stage-1 run (v25-full-s1, the capture's held buttons as the script, one
    tick before the row that shows them): opening skipped with START, title picture START,
    title menu, route select, stage intro, departure board, 21 of 21.
  - After a clear, anchored on the report card's 0x18 (the same run cannot be replayed through
    the hook's later legs): ending BGM 0x1a2, name entry 0x19d and the run-end banner's
    jingle sequence 0x1000 (0xfa, 0xf9) on the original's rows; the ending itself in
    ending-full-v-s1 (test `endings_match_the_oracle`).
  - The menus (v26-menus: title menu, options cursor, records pages, route select, each left
    with Esc): 28 of 28; the title menu's BGM starts with its first update whenever it is
    created. The port's one extra start is its own seventh options row (Port settings), which
    the original's cursor cannot reach.
* Option values, calibration and the movie (2026-12-07, batches 27–29): the options pages'
  value changes (v27-options, 29 of 30), the title menu in control mode 6 with a lever
  (v28-mode6, 32 of 33), a full controller calibration and a cancelled one (v28c, 45 of 45),
  and the attract walk with the Komachi movie, idle (v29b-movie, every one of 123 starts on
  its row) and skipped with Enter (v29c-skip, 8 of 8 compared starts). The one start missing in
  v27 and v28 is the same: see *Sound off* below.
* Sound off (0x42a4dc): the original posts its stop-all to the sound thread and then sets the
  mute byte 0x856356, and the thread drops every message while that byte is set (0x4305bd),
  so the stop never arrives: the BGM playing at the switch keeps playing until something
  stops it later. The page's confirm 0x17 is posted before the switch, so it sounds when
  sound goes off and is dropped when sound comes back on. **confirmed** (v27). The port
  plays the confirm the same way but stops every voice at the switch: a deliberate difference
  (decided 2026-12-07; sound off means silence at once), so the options walks v27 and v28
  each show one start the port does not make.
* Voice parameters (2026-12-07): the schema logs each voice's last pitch and volume
  (`vpitch0..9` = 0x8169a8 + 0x20·i + 0x1c, `vvol0..9` + 0x1e; `voice_play` resets them to 0
  and 0x7f). `trace-sound` compares them for every code the port also holds on the row (a
  value one row away counts as late, the thread runs on its own clock). In the attract demos
  of v29b-movie all 14079 compared voice rows match, after two fixes: the motor's X and the
  noise target come from the speed before the tick's integration (0x857234), and the noise's
  slow step reads the stage clock as the train task finds it (§6.3). Stage runs (batch 30,
  replays played back, one per running-noise mode: stage 7 type 9, stage 10 type 5, stage 9
  type 8, stage 4 type 10 with its bonus game; `out/traces/stage<N>-params-voices.csv`): every
  row exact, 340279 voice rows, after the bonus fixes in menus.md §12.1 (the physics task's
  motor starts at 1 and tests its own speed). `oracle_sounds_start_on_the_original_rows` now
  fails on any parameter difference in a trace that logs them.
* Sequencer switch `0x84faf8`: off from the loop exit (0x408b19) and on again three ticks later
  (0x408b3e, before the report card), so jingles after a clear play; off when attract returns
  to the title menu (0x41961e) until `Stage_Run` (0x4080ee).
* One start is allowed in `trace::sound::tests::KNOWN`: a +1 s click 0x26 the original's
  sound thread started a row late, right after starting the 0x198 jingle
  (stage4-fault-voices row 18880; 0x41011d requests it on the transfer row).

## Open questions

1. ~~Motor code source and the meaning of task+0x30~~: answered in §6.1/§6.3 (0x459e38; X = km/h ×
   39.84). Pitch and volume compared against the hook's voice columns (§10.11): exact in the
   attract demos and in stage runs of all four running-noise modes and the bonus game.
2. ~~Sequence-delay unit~~: resolved (§5, oracle): half a `Task_Tick`.
3. ~~A full catalogue of which tbl.rom maps carry text~~: resolved by the sprite surveys of
   docs/localisation.md ("Finding untranslated sprites", 2026-11-30 and 2026-12-07): every
   tilemap a run can show is either in `locales/en.toml` or art by design.
4. ~~`nosound`~~: resolved, never read (§4).
5. ~~The high byte of the 0x486b4e records~~: resolved, never read (§4); a leftover.
6. ~~Who starts code 0x1c?~~: resolved, **likely** nothing reachable. The three constant
   `0x1c` pushes all go to the release 0x420650. Of the computed starts, the per-stage codes
   (0x459e38 → 0x31, 0x459e60 → 0x32, 0x459e88 → 4/6/8/0x1a3) and the course events (kind 1,
   every stage) never give 0x1c. The only start of an arbitrary code is the arcade **sound
   test** 0x420760 ("SOUND CODE : %03XH"), an entry of the test-mode menu at 0x471890
   (MONITOR / SWITCH / SOUND TEST / CONFIGURATION / HI-SCORE …). `Task_Tick` 0x4253fb enters
   that menu (0x421e10) only on input bit 0x8000000 (the arcade TEST switch), which no PC input
   produces (input.md §6). The sequence, signal-call and departure tables were not walked
   entry by entry.
7. Whether the offset-0 notification fires at Play (§2) under Wine and real DirectSound. If not,
   the original would play one half of stale data on every start.
8. Win9x DirectSound resampling quality (nearest, linear or better) for the default
   `Interpolation`, and whether its software mixer clipped or wrapped when voices summed past
   full scale. We clamp.
9. ~~Odometer past 32767 m~~: resolved (§6.6). Stages 1 and 2 pass it (≈ 41.8 km), but with no
   class-1 point beyond it; the wrap is faithful and inaudible on the traced stages.
10. ~~The per-station index source (0x856d58)~~: the stage's station-name id list 0x4860bc
    (§10.4); pairs `id` (approach call) and `90 + id` (course event 2) are the two name blocks.
    Still open: the phrases of entries 0–4 / 90–94 (suffixes; 2 and 3 are the pass / stop
    suffixes of the approach call).
11. The meaning of the 47 sequences. Known requesters: 0x05–0x0b green calls by block
    (0x40c010), 0x11 / 0x12 / 0x25 navigator voices (0x410cb0), 0x18 first-station departure
    call (0x413370), 0x29 E3 coupling (0x411300). Course events of kind 1 in the shipped data
    request sequences 0x13, 0x16, 0x19, 0x1c–0x1f, 0x21–0x23, 0x2a, 0x2b, 0x2d, 0x2e and code 0x11;
    kind 13 plays code 0xf for 30 ticks; kind 2 uses modes 0, 1 and 2. 0x00–0x04 are menu
    jingles (menus.md). Not requested in a stage: 0x0c–0x10, 0x14, 0x15, 0x17, 0x1a, 0x1b, 0x20,
    0x24, 0x26–0x28, 0x2c (unused, or callers outside the stage loop). Needed for subtitles keyed
    by sequence ID.
12. ~~The code 0x28 condition~~: rain, answered in §10.8.
13. ~~Navigator sounds and the frame lists~~: resolved from the exe data (hud.md §3.17 table):
    every animation a stage can start (0–6, 8, 10, 11) requests its sound at counter ≤ 20,
    inside a visible length of at least 28 updates, so the sound always plays unless another
    `NaviAnim` replaces the animation first. The port reads the same lists.
14. ~~Obstacle recovery sounds~~: resolved (oracle voice columns, 2026-12-06, the hit run):
    0x2c and 0x1a start on the scene's first row, 0x1b on the shove (run 79), 0xf5 ten ticks after
    the message; all three are gone a few rows after the scene's release (scene.md §10).
15. ~~Whether a task created during the loop body updates in the same `Task_Tick`~~: answered
    (main-loop.md, 0x425320): yes when created before `Task_Tick` (the rules) or by a task with
    a later task in its list, or by an earlier list; no when its creator is the last task of the
    list or sits in a later list. `NaviAnim` from the rules updates the same tick (oracle,
    hud.md §3.9); the departure task's signal and hints wait a tick.
16. ~~Passing-train and AI-train sounds~~: modelled, see traffic.md §5 (codes 0x33, 0x1028, and
    8 / 1 + 4 for the scripted recovery's passing train).
17. ~~A game over at a station's result~~: resolved. 0x40d340 creates the time-up popup itself
    (0x40d480, between two ticks, no stop-all or 20-tick drain), and the stage loop waits on
    `0x855ff8 & 0x400` (0x4087a1) before the continue screen. Buzzer and voice land on the
    original's rows (hit-cam 22977 / 22997); flags in stage14-timeout agree (popup 150 rows,
    then the continue).
18. ~~The passing train after the obstacle scene~~: not a port error. The AI cars' sounds
    (0x33) come from their draw step, which the original skips for up to two late ticks by the
    wall clock (`FramePacer_BeginFrame` 0x436fd0, main-loop.md), so their rows depend on the
    host's speed during the capture (stage14-voices: 45 differences, ±1–3 rows, missing and
    extra). `trace-sound` counts them apart.
19. ~~Departure voices the original does not start~~ (0x97 on stages 12 and 14, 0xd2 on stage
    4, the phrase 0x167 on stage 15): every one came with all eight effect voices busy in the
    original. `voice_alloc` 0x430820 gives codes below 0x197 voices 0–7 and the rest 8–9, only
    a 0 slot is free, and a request without a slot is dropped; the port's mixer does the same.
    `trace-sound` files such plays apart (8 voices is also the most ever busy at once in about
    280 000 logged rows).
20. ~~0x32 and 0x2f one row late~~: resolved. The turnout clatter 0x4204d0 sits in list 0 and
    its creator, the train task 0x422c20, in list 2, so the clatter's first click comes in the
    tick after it is created (vs-s1: 10 turnout bursts, all on the original's row since).
21. ~~The main train's brake air (0x14) at the edges of the bonus game~~: resolved
    2026-12-06. The bonus physics update 0x4241d0 has its own brake air with no brake-air flag
    test (0x424232): it requests 0x14 when its `+0x58` is 1 and releases it when 0, so on every
    still tick. It runs after the main train task in list 2, so at the game's start (the main
    train's brakes come off) the release follows the main train's request in the same message
    queue and the voice is freed before the hook logs it (vs-s4 row 19197: 0x13 lands in voice 3
    with 0–2 free afterwards). At the end the main train's hiss is cut the same way and the
    0x14 the original shows a row later is the locomotives' own. The port released only on the
    first still tick and played the bonus sounds before the train's; both fixed, and
    `trace-sound` counts a play the same row releases as none.
22. ~~Departure voices~~: see 19.
23. ~~The coupling minigame's sounds a row late~~: resolved 2026-12-06. Only the sounds
    0x4093c0 times by its own counters (BGM 0x19a, the intro loop's 0x11 / 0x34 / 0x3f / 0x40 /
    0x36, the warning pair 0x37 / 0x3f on `local_14 % 0x5a`) were a row late; its distance
    calls (0x38, 0x11 at 7 m, 0x39–0x3d) and the outro's sounds were exact. Running the first
    step a tick earlier moved all of them and broke the drive replay, so the port now tests
    those counters one iteration ahead (`coupling::COUNTER_SOUNDS_EARLY`) and leaves the steps
    where they are. Why the original hears them a tick early is a guess: the port's step reads
    the distance after its own tick's physics, so a between-ticks request lands on the right
    row for the distance tests but not for the counters.
