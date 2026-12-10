//! The proxy DLL itself (Windows only). Loaded as `dinput.dll` from the game's BIN directory via
//! `WINEDLLOVERRIDES=dinput=n,b`; forwards `DirectInputCreateA` to the system DirectInput.
//!
//! The DirectInput objects it hands out get `CreateDevice` and the devices `GetDeviceState`
//! redirected, so input scripts can press keys (`key` lines, `script.rs`).
//!
//! On load it redirects the exe's import of `user32!PeekMessageA`. The game calls it once per
//! tick from its message pump (0x42a130, inside Task_Tick 0x4253c0, after the global tick
//! counter 0x84c494 has advanced), so the redirect sees every tick; rows come only from that call
//! (other callers peek with `PM_REMOVE`). No game code is modified.
//!
//! Configuration (environment, passed through by Wine; paths in Windows form, e.g. `Z:\...`):
//! - `SHUPPATSU_HOOK_SCHEMA`: trace schema (see `schema.rs`); required for tracing.
//! - `SHUPPATSU_HOOK_TRACE`: CSV output path.
//! - `SHUPPATSU_HOOK_INPUTS`: optional input script (see `script.rs`).
//! - `SHUPPATSU_HOOK_LOG`: optional diagnostics log.

use crate::schema::{self, Address, Field};
use crate::script::Script;
use std::ffi::c_void;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

type Hmodule = *mut c_void;
type PeekMessageFn = unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32) -> i32;
type DirectInputCreateFn =
    unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut c_void) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(name: *const u8) -> Hmodule;
    fn LoadLibraryA(name: *const u8) -> Hmodule;
    fn GetProcAddress(module: Hmodule, name: *const u8) -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, size: usize, prot: u32, old: *mut u32) -> i32;
    fn GetCurrentThreadId() -> u32;
}

const PAGE_READWRITE: u32 = 0x04;
const DLL_PROCESS_ATTACH: u32 = 1;
const E_FAIL: i32 = 0x8000_4005_u32 as i32;

/// Globals of the original (docs/re/main-loop.md, input.md).
const GLOBAL_TICK: u32 = 0x84c494;
const PHASE_FLAGS: u32 = 0x855ff8;
/// Second flags word; bit 4 = paused (`Task_Tick` 0x4253c0 then skips the tick increment).
const GAME_FLAGS: u32 = 0x855ffc;
const GAME_PAUSED: u32 = 4;
/// Phase flag bit set while the driving loop runs (main-loop.md §5, likely).
const PHASE_DRIVING: u32 = 0x200;
/// Phase flag bit set during the pre-departure wait (doors, countdown; main-loop.md §5).
const PHASE_WAITING: u32 = 0x800;
/// Phase flag bits: the stage loop runs, the station result, the continue screen (with the
/// coast after a game over; rules.md §2).
const PHASE_STAGE: u32 = 0x2;
const PHASE_RESULT: u32 = 0x40;
const PHASE_CONTINUE: u32 = 0x10;
const POWER_NOTCH: u32 = 0x829d00;
/// Task list 2 (head, tail, disabled; main-loop.md §2) and the physics task's update function.
const TASK_LIST_2: u32 = 0x84c198;
const PHYSICS_UPDATE: u32 = 0x422c20;
const BRAKE_NOTCH: u32 = 0x829d04;

static ORIGINAL_PEEK: AtomicUsize = AtomicUsize::new(0);
/// Keys the script holds down for the next keyboard poll ([`script::KEY_HORN`] etc. bits).
static SCRIPT_KEYS: AtomicUsize = AtomicUsize::new(0);
/// `IDirectInputA::CreateDevice` before the redirect.
static ORIGINAL_CREATE_DEVICE: AtomicUsize = AtomicUsize::new(0);
/// `GetDeviceState` before the redirect, per device vtable (keyboard, joystick, mouse).
static ORIGINAL_GET_STATE: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

type CreateDeviceFn =
    unsafe extern "system" fn(*mut c_void, *const c_void, *mut *mut c_void, *mut c_void) -> i32;
type GetDeviceStateFn = unsafe extern "system" fn(*mut c_void, u32, *mut u8) -> i32;
/// COM vtable slots: `IDirectInputA::CreateDevice`, `IDirectInputDeviceA::GetDeviceState`.
const SLOT_CREATE_DEVICE: usize = 3;
const SLOT_GET_DEVICE_STATE: usize = 9;
/// The keyboard's `GetDeviceState` buffer (256 key bytes, 0x80 = down), DIK codes.
const KEYBOARD_STATE_LEN: u32 = 256;
const DIK_RETURN: usize = 0x1c;
const DIK_SPACE: usize = 0x39;
static STATE: Mutex<Option<HookState>> = Mutex::new(None);

struct HookState {
    image_base: usize,
    image_size: usize,
    fields: Vec<Field>,
    trace: Option<BufWriter<File>>,
    script: Option<Script>,
    log: Option<File>,
    /// Thread that logged the last row (logged to the diagnostics log when it changes: which
    /// `PeekMessageA` caller sees a new tick first decides the row alignment, physics.md §8).
    last_thread: u32,
    driving_tick: Option<u32>,
    /// Driving legs started so far (the script section in use is `legs − 1`).
    legs: usize,
    /// The last tick had the pre-departure flag (`from wait` scripts start a leg on its rise).
    was_waiting: bool,
    rows: u64,
}

impl HookState {
    fn log(&mut self, msg: &str) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{msg}");
        }
    }

    /// Reads `len` bytes at a VA inside the exe image.
    fn read(&self, va: u32, len: usize) -> Option<Vec<u8>> {
        let start = (va as usize).checked_sub(self.image_base)?;
        if start + len > self.image_size {
            return None;
        }
        let mut out = vec![0u8; len];
        // SAFETY: `va..va+len` lies inside the exe's mapped image (checked against SizeOfImage
        // above); the loader maps the whole image readable, and these are plain data globals.
        unsafe { std::ptr::copy_nonoverlapping(va as usize as *const u8, out.as_mut_ptr(), len) };
        Some(out)
    }

    /// Reads `len` bytes of a heap object (a task allocated by the game). Only used for
    /// pointers found by walking the game's own task list.
    fn read_heap(&self, addr: u32, len: usize) -> Option<Vec<u8>> {
        if addr < 0x10000 {
            return None;
        }
        let mut out = vec![0u8; len];
        // SAFETY: `addr` comes from the game's live task list (see `find_physics_task`), i.e. a
        // malloc'd task object of at least 0x30 + task data bytes; we read on the game thread,
        // so the list cannot change concurrently. Offsets come from docs/re/physics.md §8.
        unsafe { std::ptr::copy_nonoverlapping(addr as usize as *const u8, out.as_mut_ptr(), len) };
        Some(out)
    }

    /// Walks task list 2 for the task whose update function is the physics task's.
    fn find_physics_task(&self) -> Option<u32> {
        self.find_task(TASK_LIST_2, PHYSICS_UPDATE)
    }

    /// Walks a task list (its head at `list`) for the first task with update function `update`.
    fn find_task(&self, list: u32, update_fn: u32) -> Option<u32> {
        let mut node = self.read_u32(list)?;
        for _ in 0..1024 {
            if node == 0 {
                return None;
            }
            let update = self.read_heap(node + 8, 4)?;
            if u32::from_le_bytes([update[0], update[1], update[2], update[3]]) == update_fn {
                return Some(node);
            }
            let next = self.read_heap(node + 4, 4)?;
            node = u32::from_le_bytes([next[0], next[1], next[2], next[3]]);
        }
        None
    }

    fn read_u32(&self, va: u32) -> Option<u32> {
        self.read(va, 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn write_i32(&self, va: u32, value: i32) -> bool {
        let Some(start) = (va as usize).checked_sub(self.image_base) else {
            return false;
        };
        if start + 4 > self.image_size {
            return false;
        }
        // SAFETY: inside the exe image (checked above) in its writable data/BSS section; the
        // game thread is the caller (we run inside its message pump), so there is no
        // concurrent access to these input globals.
        unsafe { (va as usize as *mut i32).write_unaligned(value) };
        true
    }

    /// Per-tick work, called from the redirected PeekMessageA.
    fn on_pump(&mut self) {
        let Some(tick) = self.read_u32(GLOBAL_TICK) else {
            return;
        };
        // One row per unpaused `Task_Tick` (0x4253c0 skips its increment while 0x855ffc & 4).
        // Not "per new tick value": replay playback can write a stored tick that the next
        // increment turns into the value already logged (input.md §7).
        if self
            .read_u32(GAME_FLAGS)
            .is_some_and(|f| f & GAME_PAUSED != 0)
        {
            return;
        }
        // SAFETY: GetCurrentThreadId has no preconditions.
        let thread = unsafe { GetCurrentThreadId() };
        if thread != self.last_thread {
            self.last_thread = thread;
            self.log(&format!("tick {tick}: rows from thread {thread:#x}"));
        }
        let flags = self.read_u32(PHASE_FLAGS).unwrap_or(0);
        let driving = flags & PHASE_DRIVING != 0;
        let waiting = flags & PHASE_WAITING != 0;
        let from_wait = self.script.as_ref().is_some_and(Script::from_wait);
        let mut levers = driving;
        if from_wait {
            // Legs start with the pre-departure wait; the count runs on through the setup tick
            // between the wait and driving. The levers are set through the whole stage loop,
            // holds included (an obstacle scene, a recovery, the stop wait), as the port records
            // its inputs on every tick; not on the result and continue screens.
            if waiting && !self.was_waiting {
                self.legs += 1;
                self.driving_tick = Some(0);
            } else {
                self.driving_tick = self.driving_tick.map(|t| t + 1);
            }
            let in_stage = flags & PHASE_STAGE != 0 && flags & (PHASE_RESULT | PHASE_CONTINUE) == 0;
            levers = waiting || driving || in_stage;
        } else {
            if driving && self.driving_tick.is_none() {
                self.legs += 1;
            }
            self.driving_tick = if driving {
                Some(self.driving_tick.map_or(0, |t| t + 1))
            } else {
                None
            };
        }
        self.was_waiting = waiting;
        let mut keys = 0;
        if let (true, Some(dt), Some(script)) = (levers, self.driving_tick, &self.script) {
            let leg = self.legs.saturating_sub(1);
            if let Some((notch, brake)) = script.at(leg, dt) {
                self.write_i32(POWER_NOTCH, notch);
                self.write_i32(BRAKE_NOTCH, brake);
            }
            keys = script.keys_at(leg, dt);
        }
        // Read by the keyboard poll that follows, like the notches written above.
        SCRIPT_KEYS.store(usize::from(keys), Ordering::Release);
        if self.trace.is_some() {
            let physics_task = self.find_physics_task();
            let mut row = String::new();
            row.push_str(&self.driving_tick.map_or(-1, i64::from).to_string());
            for f in &self.fields {
                row.push(',');
                let value = if f.ty == schema::FieldType::FpuCw {
                    Some(fpu_control_word().to_le_bytes().to_vec())
                } else if f.ty == schema::FieldType::WallTime {
                    Some(wall_micros().to_le_bytes().to_vec())
                } else {
                    match f.address {
                        Address::Global(va) => self.read(va, f.ty.size()),
                        Address::PhysicsTask(off) => physics_task
                            .and_then(|t| self.read_heap(t.wrapping_add(off), f.ty.size())),
                        Address::Task {
                            list,
                            update,
                            offset,
                        } => self
                            .find_task(list, update)
                            .and_then(|t| self.read_heap(t.wrapping_add(offset), f.ty.size())),
                    }
                };
                match value {
                    Some(b) => f.ty.format(&b, &mut row),
                    None => row.push('?'),
                }
            }
            if let Some(t) = &mut self.trace {
                let _ = writeln!(t, "{row}");
                self.rows += 1;
                if self.rows.is_multiple_of(30) {
                    let _ = t.flush();
                }
            }
        }
    }
}

/// The x87 control word of the current thread (precision bits 8–9: 00 = 24-bit, 10 = 53-bit,
/// 11 = 64-bit), to settle the physics precision question (physics.md).
fn fpu_control_word() -> u16 {
    let mut cw: u16 = 0;
    // SAFETY: `fnstcw` only stores the control word to the given memory; no other state changes.
    unsafe { std::arch::asm!("fnstcw [{}]", in(reg) &mut cw, options(nostack)) };
    cw
}

unsafe extern "system" fn peek_message_hook(
    msg: *mut c_void,
    hwnd: *mut c_void,
    min: u32,
    max: u32,
    remove: u32,
) -> i32 {
    // Only the pump's own call (0x42a130: no filter, PM_NOREMOVE). The window loop 0x430230 and
    // 0x449540 also peek (PM_REMOVE), at other points of a tick: when replay playback has
    // written a stored tick into 0x84c494 they would see a "new" tick and log a row in the
    // middle of a tick (input.md §7).
    if (min, max, remove) == (0, 0, 0)
        && let Ok(mut guard) = STATE.lock()
        && let Some(state) = guard.as_mut()
    {
        state.on_pump();
    }
    let original = ORIGINAL_PEEK.load(Ordering::Acquire);
    if original == 0 {
        return 0;
    }
    // SAFETY: `original` is the address of user32!PeekMessageA saved from the IAT before it was
    // replaced; the signature matches the Win32 declaration.
    unsafe {
        let f: PeekMessageFn = std::mem::transmute::<usize, PeekMessageFn>(original);
        f(msg, hwnd, min, max, remove)
    }
}

/// Reads a u32 at `base + off` of the loaded exe image.
///
/// # Safety
/// `base` must be the exe's image base and `off` within its headers or mapped image.
unsafe fn rd32(base: usize, off: usize) -> u32 {
    // SAFETY: guaranteed by the caller.
    unsafe { ((base + off) as *const u32).read_unaligned() }
}

/// Case-insensitive comparison of a NUL-terminated string in the image with `name`.
///
/// # Safety
/// `ptr` must point to a NUL-terminated string.
unsafe fn cstr_eq(ptr: *const u8, name: &str) -> bool {
    // SAFETY: guaranteed by the caller.
    let s = unsafe { std::ffi::CStr::from_ptr(ptr.cast()) };
    s.to_bytes().eq_ignore_ascii_case(name.as_bytes())
}

/// Replaces the exe's IAT entry for `dll!func` with `hook`; returns the original pointer.
///
/// # Safety
/// `base` must be the loaded exe's image base.
unsafe fn patch_iat(base: usize, dll: &str, func: &str, hook: usize) -> Option<usize> {
    // SAFETY: walking the loader-validated PE headers and import directory of our own exe.
    unsafe {
        let pe = rd32(base, 0x3c) as usize;
        let opt = pe + 24;
        let import_rva = rd32(base, opt + 96 + 8) as usize;
        if import_rva == 0 {
            return None;
        }
        let mut desc = base + import_rva;
        loop {
            let ilt = rd32(desc, 0) as usize;
            let name = rd32(desc, 12) as usize;
            let iat = rd32(desc, 16) as usize;
            if name == 0 {
                return None;
            }
            if cstr_eq((base + name) as *const u8, dll) {
                let names = if ilt != 0 { ilt } else { iat };
                let mut i = 0;
                loop {
                    let entry = rd32(base, names + i * 4) as usize;
                    if entry == 0 {
                        break;
                    }
                    if entry & 0x8000_0000 == 0 && cstr_eq((base + entry + 2) as *const u8, func) {
                        let slot = (base + iat + i * 4) as *mut usize;
                        let mut old = 0u32;
                        if VirtualProtect(slot.cast(), 4, PAGE_READWRITE, &mut old) == 0 {
                            return None;
                        }
                        let original = slot.read_unaligned();
                        slot.write_unaligned(hook);
                        VirtualProtect(slot.cast(), 4, old, &mut old);
                        return Some(original);
                    }
                    i += 1;
                }
            }
            desc += 20;
        }
    }
}

fn install() {
    let env_file = |var: &str| std::env::var(var).ok().filter(|s| !s.is_empty());
    let log = env_file("SHUPPATSU_HOOK_LOG").and_then(|p| File::create(p).ok());
    // SAFETY: GetModuleHandleA(NULL) returns the exe's base, valid for the process lifetime.
    let base = unsafe { GetModuleHandleA(std::ptr::null()) } as usize;
    // SAFETY: base is the exe image; SizeOfImage is at optional header + 56.
    let image_size = unsafe { rd32(base, rd32(base, 0x3c) as usize + 24 + 56) } as usize;
    let mut state = HookState {
        image_base: base,
        image_size,
        fields: Vec::new(),
        trace: None,
        script: None,
        log,
        last_thread: 0,
        driving_tick: None,
        legs: 0,
        was_waiting: false,
        rows: 0,
    };
    state.log(&format!(
        "shuppatsu-hook: exe base {base:#x}, size {image_size:#x}"
    ));
    if let Some(path) = env_file("SHUPPATSU_HOOK_SCHEMA") {
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| schema::parse(&t))
        {
            Ok(fields) => state.fields = fields,
            Err(e) => state.log(&format!("schema {path}: {e}")),
        }
    }
    if let Some(path) = env_file("SHUPPATSU_HOOK_TRACE") {
        match File::create(&path) {
            Ok(f) => {
                let mut w = BufWriter::new(f);
                let _ = writeln!(w, "{}", schema::header(&state.fields));
                state.trace = Some(w);
            }
            Err(e) => state.log(&format!("trace {path}: {e}")),
        }
    }
    if let Some(path) = env_file("SHUPPATSU_HOOK_INPUTS") {
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| Script::parse(&t))
        {
            Ok(s) => state.script = Some(s),
            Err(e) => state.log(&format!("inputs {path}: {e}")),
        }
    }
    // SAFETY: base is our exe; the hook has the PeekMessageA signature.
    match unsafe {
        patch_iat(
            base,
            "user32.dll",
            "PeekMessageA",
            peek_message_hook as *const () as usize,
        )
    } {
        Some(orig) => {
            ORIGINAL_PEEK.store(orig, Ordering::Release);
            state.log("shuppatsu-hook: PeekMessageA redirected");
        }
        None => state.log("shuppatsu-hook: PeekMessageA import not found"),
    }
    if let Ok(mut g) = STATE.lock() {
        *g = Some(state);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(_module: Hmodule, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        install();
    }
    1
}

/// Forwards to the system DirectInput (Wine's builtin when loaded by full path).
///
/// # Safety
/// Called by the game with the DirectInputCreateA contract.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DirectInputCreateA(
    instance: *mut c_void,
    version: u32,
    out: *mut *mut c_void,
    outer: *mut c_void,
) -> i32 {
    // SAFETY: loading the system DLL by absolute path and resolving a documented export.
    unsafe {
        let module = LoadLibraryA(c"C:\\windows\\system32\\dinput.dll".as_ptr().cast());
        if module.is_null() {
            return E_FAIL;
        }
        let proc = GetProcAddress(module, c"DirectInputCreateA".as_ptr().cast());
        if proc.is_null() {
            return E_FAIL;
        }
        let f: DirectInputCreateFn = std::mem::transmute::<*mut c_void, DirectInputCreateFn>(proc);
        let hr = f(instance, version, out, outer);
        if hr >= 0 && !out.is_null() && !(*out).is_null() {
            // `*out` is the IDirectInputA just created: its first field is the vtable.
            let vtable = (*out).cast::<usize>().read();
            if let Some(orig) = patch_slot(
                vtable,
                SLOT_CREATE_DEVICE,
                create_device_hook as *const () as usize,
            ) {
                ORIGINAL_CREATE_DEVICE.store(orig, Ordering::Release);
            }
        }
        hr
    }
}

/// Replaces COM vtable slot `slot` of `vtable` with `hook`; returns the previous entry, or
/// `None` when it already is the hook (vtables are shared between objects) or cannot be written.
///
/// # Safety
/// `vtable` must be a live COM vtable with more than `slot` entries.
unsafe fn patch_slot(vtable: usize, slot: usize, hook: usize) -> Option<usize> {
    // SAFETY: guaranteed by the caller; the page is made writable for the one store.
    unsafe {
        let p = (vtable + slot * 4) as *mut usize;
        let original = p.read();
        if original == hook {
            return None;
        }
        let mut old = 0u32;
        if VirtualProtect(p.cast(), 4, PAGE_READWRITE, &mut old) == 0 {
            return None;
        }
        p.write(hook);
        VirtualProtect(p.cast(), 4, old, &mut old);
        Some(original)
    }
}

/// `IDirectInputA::CreateDevice`: forwards, then redirects the new device's `GetDeviceState`.
unsafe extern "system" fn create_device_hook(
    this: *mut c_void,
    guid: *const c_void,
    out: *mut *mut c_void,
    outer: *mut c_void,
) -> i32 {
    let original = ORIGINAL_CREATE_DEVICE.load(Ordering::Acquire);
    if original == 0 {
        return E_FAIL;
    }
    // SAFETY: `original` is the CreateDevice entry saved from this interface's vtable, with the
    // documented signature; `out` is the caller's pointer, checked before use.
    unsafe {
        let f: CreateDeviceFn = std::mem::transmute::<usize, CreateDeviceFn>(original);
        let hr = f(this, guid, out, outer);
        if hr >= 0 && !out.is_null() && !(*out).is_null() {
            let vtable = (*out).cast::<usize>().read();
            if let Some(orig) = patch_slot(
                vtable,
                SLOT_GET_DEVICE_STATE,
                get_device_state_hook as *const () as usize,
            ) && let Ok(mut v) = ORIGINAL_GET_STATE.lock()
            {
                v.push((vtable, orig));
            }
        }
        hr
    }
}

/// `IDirectInputDeviceA::GetDeviceState`: forwards, then presses the script's keys in a
/// keyboard state (the joystick's state passes unchanged).
unsafe extern "system" fn get_device_state_hook(this: *mut c_void, len: u32, data: *mut u8) -> i32 {
    // SAFETY: `this` is a device whose vtable we patched; its first field is that vtable.
    let vtable = unsafe { this.cast::<usize>().read() };
    let original = ORIGINAL_GET_STATE
        .lock()
        .ok()
        .and_then(|v| v.iter().find(|&&(t, _)| t == vtable).map(|&(_, o)| o));
    let Some(original) = original else {
        return E_FAIL;
    };
    // SAFETY: the saved entry of this vtable, with the documented signature; for a keyboard
    // `data` holds `len` = 256 bytes, written by the call before we touch it.
    unsafe {
        let f: GetDeviceStateFn = std::mem::transmute::<usize, GetDeviceStateFn>(original);
        let hr = f(this, len, data);
        if hr >= 0 && len == KEYBOARD_STATE_LEN && !data.is_null() {
            let keys = SCRIPT_KEYS.load(Ordering::Acquire) as u8;
            if keys & crate::script::KEY_HORN != 0 {
                data.add(DIK_SPACE).write(0x80);
            }
            if keys & crate::script::KEY_CONFIRM != 0 {
                data.add(DIK_RETURN).write(0x80);
            }
        }
        hr
    }
}

/// Microseconds since 1970 by the system clock (Wine: the host's real-time clock), for the
/// `walltime` column; 0 if the clock is before 1970.
fn wall_micros() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as u64)
}
