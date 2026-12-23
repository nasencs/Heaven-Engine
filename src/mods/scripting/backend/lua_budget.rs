//! Watchdog that stops runaway Lua scripts, like Rhai's operation limit.
//!
//! Each call from the engine into Lua (a hook, a callback, a script's top level) may run Lua
//! for [`LUA_MAX_CALL_MS`]; time spent inside engine functions the script calls does not count.
//! A watchdog thread checks running calls every [`LUA_WATCHDOG_POLL_MS`] and, when one is over
//! its time, arms a count hook that fails on every instruction, so the call ends with an error
//! even if the script catches it with `pcall` or runs it in a coroutine.
//!
//! # Why a watchdog and not an instruction count
//!
//! This used to be a count hook armed all the time (checked every 10 000 instructions, 50 M per
//! call). In LuaJIT any count or line hook switches the interpreter to its slower hook dispatch
//! for every instruction, whatever the interval: measured on the maintainer's machine, recursive
//! calls ran ~50 % slower and numeric loops ~30 % slower, with the same cost every 10 000 or
//! every 10 M instructions. Arming the hook only for a call that already ran too long keeps the
//! interpreter at full speed in every call that behaves.
//!
//! The trade-off: the limit is wall-clock time, not instructions, so where a runaway script is
//! cut differs between machines (and a call that takes over the limit on a slow machine is
//! stopped there only). It only matters for a script that is already freezing the game.
//!
//! # Why the JIT stays off
//!
//! LuaJIT never calls hooks inside compiled traces, so with the JIT on (`StdLib::JIT` loaded)
//! `while true do end` cannot be stopped at all (the benchmark confirmed it hangs). The VM is
//! created without the `jit` library, which leaves the compiler off.
//!
//! # Arming from another thread
//!
//! The watchdog calls `lua_sethook` from its own thread while the game thread runs the VM.
//! LuaJIT supports this: `lua_sethook` only stores the hook and rewrites the dispatch table one
//! word at a time, and LuaJIT does the same itself (its stand-alone interpreter sets a hook from
//! the SIGINT handler, and its profiler sets its hook from a timer thread on platforms without
//! SIGPROF). Every other hook change, and the end of every call, goes through the same lock as
//! the watchdog, so the two never race with each other.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, ffi};

use crate::utils::constants::{LUA_MAX_CALL_MS, LUA_WATCHDOG_POLL_MS};

/// Main thread of a VM, kept for the watchdog thread.
#[derive(Clone, Copy)]
struct StatePtr(*mut ffi::lua_State);

// SAFETY: the pointer is only used by `lua_sethook` while `Watch::armed` is locked and a call
// into the VM is running (`deadline_ns != 0`), during which the VM cannot be closed; see
// `Watch::arm_if_over`.
unsafe impl Send for StatePtr {}
// SAFETY: as above; the pointer itself is never written after `install`.
unsafe impl Sync for StatePtr {}

struct Watch {
    state: StatePtr,
    /// mlua's hook trampoline, which calls the callback set in `install`.
    hook: ffi::lua_Hook,
    /// When the running call is over its time, in nanoseconds since [`epoch`]; 0 while no Lua
    /// runs (no call, or the call is inside an engine function).
    deadline_ns: AtomicU64,
    /// Whether the hook is armed. Its lock orders arming (watchdog) with entering and leaving
    /// calls (game thread).
    armed: Mutex<bool>,
}

struct Budget(Arc<Watch>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// Nanoseconds since [`epoch`], never 0 (0 means "no deadline").
fn now_ns() -> u64 {
    u64::try_from(epoch().elapsed().as_nanos())
        .unwrap_or(u64::MAX)
        .max(1)
}

const MAX_CALL_NS: u64 = LUA_MAX_CALL_MS * 1_000_000;

impl Watch {
    fn arm_if_over(&self, now: u64) {
        let mut armed = lock(&self.armed);
        let deadline = self.deadline_ns.load(Ordering::Acquire);
        if *armed || deadline == 0 || now < deadline {
            return;
        }
        // SAFETY: `deadline != 0` read under the lock means a call into the VM is running (it
        // is set non-zero only inside a call, and cleared under this lock when the outermost
        // call ends), so the VM and its main state are alive. Calling `lua_sethook` while the
        // game thread runs the VM is supported by LuaJIT (see the module docs).
        unsafe {
            ffi::lua_sethook(self.state.0, Some(self.hook), ffi::LUA_MASKCOUNT, 1);
        }
        *armed = true;
    }

    fn disarm(&self, armed: &mut bool) {
        if *armed {
            // SAFETY: called on the thread running the VM, between Lua instructions, while the
            // VM is alive (from a call guard).
            unsafe {
                ffi::lua_sethook(self.state.0, None, 0, 0);
            }
            *armed = false;
        }
    }

    /// Starts a call with a full time budget; returns the deadline to restore when it ends.
    fn enter(&self) -> u64 {
        let mut armed = lock(&self.armed);
        // An alarm meant for an enclosing call must not cut this one.
        self.disarm(&mut armed);
        self.deadline_ns
            .swap(now_ns().saturating_add(MAX_CALL_NS), Ordering::AcqRel)
    }

    fn leave(&self, previous: u64) {
        let mut armed = lock(&self.armed);
        self.disarm(&mut armed);
        self.deadline_ns.store(previous, Ordering::Release);
    }
}

type Watched = Mutex<Vec<Weak<Watch>>>;

/// The VMs the watchdog looks at; starts the watchdog thread the first time.
fn watched() -> Result<&'static Watched, String> {
    static WATCHED: OnceLock<Result<Watched, String>> = OnceLock::new();
    WATCHED
        .get_or_init(|| {
            std::thread::Builder::new()
                .name("lua-watchdog".to_string())
                .spawn(watchdog_loop)
                .map(|_| Mutex::new(Vec::new()))
                .map_err(|err| format!("failed to start the Lua watchdog thread: {err}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn watchdog_loop() {
    loop {
        std::thread::sleep(Duration::from_millis(LUA_WATCHDOG_POLL_MS));
        let Ok(list) = watched() else {
            return;
        };
        let now = now_ns();
        lock(list).retain(|weak| match weak.upgrade() {
            Some(watch) => {
                watch.arm_if_over(now);
                true
            }
            None => false,
        });
    }
}

/// Installs the watchdog on a new VM.
pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.set_global_hook(HookTriggers::new().every_nth_instruction(1), |_, _| {
        Err(mlua::Error::runtime(format!(
            "script ran for more than {LUA_MAX_CALL_MS} ms in one call (infinite loop?)"
        )))
    })?;
    let mut found = None;
    // SAFETY: `exec_raw` hands over the VM's main state under mlua's lock; the closure only
    // reads the hook mlua just set and clears it, neither of which raises Lua errors.
    unsafe {
        lua.exec_raw::<()>((), |state| {
            found = ffi::lua_gethook(state).map(|hook| (StatePtr(state), hook));
            ffi::lua_sethook(state, None, 0, 0);
        })?;
    }
    let Some((state, hook)) = found else {
        return Err(mlua::Error::runtime(
            "the Lua watchdog hook was not installed",
        ));
    };
    let watch = Arc::new(Watch {
        state,
        hook,
        deadline_ns: AtomicU64::new(0),
        armed: Mutex::new(false),
    });
    let list = watched().map_err(mlua::Error::runtime)?;
    lock(list).push(Arc::downgrade(&watch));
    lua.set_app_data(Budget(watch));
    Ok(())
}

/// Times one call from the engine into Lua; it gets a full budget and ends when dropped.
pub(super) struct CallGuard {
    watch: Option<Arc<Watch>>,
    previous_deadline_ns: u64,
}

pub(super) fn enter(lua: &Lua) -> CallGuard {
    let watch = lua.app_data_ref::<Budget>().map(|b| Arc::clone(&b.0));
    let previous_deadline_ns = watch.as_ref().map_or(0, |w| w.enter());
    CallGuard {
        watch,
        previous_deadline_ns,
    }
}

impl Drop for CallGuard {
    fn drop(&mut self) {
        if let Some(watch) = &self.watch {
            watch.leave(self.previous_deadline_ns);
        }
    }
}

/// Handle for engine functions called from Lua: their time does not count against the call.
#[derive(Clone)]
pub(super) struct HostClock(Option<Arc<Watch>>);

pub(super) fn host_clock(lua: &Lua) -> HostClock {
    HostClock(lua.app_data_ref::<Budget>().map(|b| Arc::clone(&b.0)))
}

impl HostClock {
    /// Runs an engine function with the call's clock stopped.
    pub(super) fn paused<R>(&self, f: impl FnOnce() -> R) -> R {
        let Some(watch) = &self.0 else {
            return f();
        };
        let deadline = watch.deadline_ns.swap(0, Ordering::AcqRel);
        let left_ns = deadline.saturating_sub(now_ns());
        let out = f();
        if deadline != 0 {
            watch
                .deadline_ns
                .store(now_ns().saturating_add(left_ns), Ordering::Release);
        }
        out
    }
}
