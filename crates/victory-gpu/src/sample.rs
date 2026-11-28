//! A sampling profile of threads of ours (`VICTORY_SAMPLE=<file>`; 507KAZ).
//!
//! The timeline says which of our spans a frame waits for; it does not say
//! which functions inside them take the time. About a thousand times a
//! second a thread of its own suspends each thread asked for, reads where it
//! is and unwinds nine callers, and resumes it. Every ten seconds the counts
//! go to `<file>`: one line a place, most first: the count, the thread's
//! name, then each frame as `victory+<offset>` (the program, at its preferred
//! base) or `<module>+<offset>`. The offsets are named afterwards from the
//! program's symbols. Without the variable nothing is made.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, HMODULE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, CONTEXT_INTEGER_AMD64, GetThreadContext, RtlLookupFunctionEntry, RtlVirtualUnwind,
    UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
    GetModuleHandleExW, GetModuleHandleW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, ResumeThread, SuspendThread};

/// Frames kept a sample: where it is and three callers.
const DEPTH: usize = 10;

struct Watched {
    name: &'static str,
    handle: usize,
}

#[derive(Default)]
struct Counts {
    by_place: HashMap<(usize, [usize; DEPTH]), u64>,
    samples: u64,
}

fn file() -> Option<&'static std::path::Path> {
    static FILE: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| std::env::var_os("VICTORY_SAMPLE").filter(|v| !v.is_empty()).map(Into::into)).as_deref()
}

static WATCHED: Mutex<Vec<Watched>> = Mutex::new(Vec::new());
static COUNTS: Mutex<Option<Counts>> = Mutex::new(None);

/// Asks for the calling thread to be sampled, under `name` (once a thread).
pub(crate) fn watch_this(name: &'static str) {
    if file().is_none() {
        return;
    }
    let mut handle: HANDLE = std::ptr::null_mut();
    // SAFETY: a real handle to the calling thread, for the sampler to suspend.
    let ok = unsafe {
        DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &mut handle, 0, 0, DUPLICATE_SAME_ACCESS)
    };
    if ok == 0 {
        return;
    }
    WATCHED.lock().unwrap_or_else(|e| e.into_inner()).push(Watched { name, handle: handle as usize });
    start();
}

fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("victory-sampler".into()).spawn(|| {
            let mut last_write = std::time::Instant::now();
            // Made here, once: nothing may take the heap's lock while a thread is
            // suspended, which may hold it (the first version froze the game so).
            let mut context: Box<Aligned> = Box::new(Aligned(unsafe { std::mem::zeroed() }));
            loop {
                std::thread::sleep(std::time::Duration::from_millis(1));
                let watched: Vec<(usize, &'static str)> =
                    WATCHED.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|w| (w.handle, w.name)).collect();
                for (i, (handle, _)) in watched.iter().enumerate() {
                    if let Some(frames) = sample(*handle as HANDLE, &mut context) {
                        let mut counts = COUNTS.lock().unwrap_or_else(|e| e.into_inner());
                        let counts = counts.get_or_insert_with(Counts::default);
                        *counts.by_place.entry((i, frames)).or_default() += 1;
                        counts.samples += 1;
                    }
                }
                if last_write.elapsed().as_secs() >= 10 {
                    last_write = std::time::Instant::now();
                    let names: Vec<&'static str> = watched.iter().map(|w| w.1).collect();
                    write(&names);
                }
            }
        });
        tracing::info!(file = %file().map_or(String::new(), |f| f.display().to_string()), "threads of ours are sampled (VICTORY_SAMPLE)");
    });
}

/// Where the thread is, and nine callers (0 where the unwind stopped).
fn sample(thread: HANDLE, context: &mut Aligned) -> Option<[usize; DEPTH]> {
    // SAFETY: a handle of ours; the thread is resumed below whatever happens.
    if unsafe { SuspendThread(thread) } == u32::MAX {
        return None;
    }
    // Nothing below allocates or takes a lock of ours until the resume.
    context.0 = unsafe { std::mem::zeroed() };
    context.0.ContextFlags = CONTEXT_CONTROL_AMD64 | CONTEXT_INTEGER_AMD64;
    // SAFETY: an aligned CONTEXT of ours for a suspended thread.
    let got = unsafe { GetThreadContext(thread, &mut context.0) } != 0;
    let mut frames = [0usize; DEPTH];
    if got {
        let c = &mut context.0;
        for (depth, frame) in frames.iter_mut().enumerate() {
            let pc = c.Rip;
            if pc == 0 {
                break;
            }
            *frame = pc as usize;
            let mut base = 0u64;
            // SAFETY: looks up the unwind data of the code at `pc`.
            let entry = unsafe { RtlLookupFunctionEntry(pc, &mut base, std::ptr::null_mut()) };
            if entry.is_null() {
                // Only where it was stopped can code without unwind data be
                // taken for a leaf; deeper, a guess could read anywhere.
                if depth > 0 {
                    break;
                }
                // A leaf: the return address is at the top of the stack.
                // SAFETY: the suspended thread's own stack, in this process.
                c.Rip = unsafe { *(c.Rsp as *const u64) };
                c.Rsp += 8;
            } else {
                let mut handler_data = std::ptr::null_mut();
                let mut frame_pointer = 0u64;
                // SAFETY: unwinds one frame of the suspended thread's context.
                unsafe {
                    RtlVirtualUnwind(
                        UNW_FLAG_NHANDLER,
                        base,
                        pc,
                        entry,
                        c,
                        &mut handler_data,
                        &mut frame_pointer,
                        std::ptr::null_mut(),
                    );
                }
            }
        }
    }
    // SAFETY: suspended above.
    unsafe { ResumeThread(thread) };
    got.then_some(frames)
}

#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// The program's own base, and its preferred one (where the symbols put it).
fn program_base() -> usize {
    // SAFETY: the process's own module.
    unsafe { GetModuleHandleW(std::ptr::null()) as usize }
}

/// `victory+<offset>` for the program, `<module>+<offset>` for another.
fn place(at: usize, modules: &mut HashMap<usize, String>) -> String {
    if at == 0 {
        return "-".into();
    }
    let mut module: HMODULE = std::ptr::null_mut();
    // SAFETY: looks up the module holding `at`, without a reference.
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            at as *const u16,
            &mut module,
        )
    };
    if ok == 0 {
        return format!("?{at:#x}");
    }
    let base = module as usize;
    if base == program_base() {
        return format!("victory+{:#x}", at - base);
    }
    let name = modules.entry(base).or_insert_with(|| {
        let mut buf = [0u16; 260];
        // SAFETY: room for the name.
        let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        let path = String::from_utf16_lossy(&buf[..n]);
        path.rsplit('\\').next().unwrap_or("?").to_owned()
    });
    format!("{name}+{:#x}", at - base)
}

fn write(names: &[&'static str]) {
    let Some(file) = file() else { return };
    let (entries, samples) = {
        let counts = COUNTS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(counts) = counts.as_ref() else { return };
        let mut entries: Vec<((usize, [usize; DEPTH]), u64)> = counts.by_place.iter().map(|(k, v)| (*k, *v)).collect();
        entries.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        entries.truncate(4000);
        (entries, counts.samples)
    };
    let mut modules = HashMap::new();
    let mut text = format!("{samples} samples\n");
    for ((thread, frames), count) in entries {
        let name = names.get(thread).copied().unwrap_or("?");
        let places: Vec<String> = frames.iter().map(|&f| place(f, &mut modules)).collect();
        text.push_str(&format!("{count} {name} {}\n", places.join(" ")));
    }
    let _ = std::fs::write(file, text);
}

/// Lets go of the handles (not needed before the process ends).
#[allow(dead_code)]
pub(crate) fn stop() {
    for w in WATCHED.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        // SAFETY: a handle of ours.
        unsafe { CloseHandle(w.handle as HANDLE) };
    }
}

/// [`watch_this`], once for the calling thread (for a title's thread seen at
/// a call of ours).
pub(crate) fn watch_once(name: &'static str) {
    if file().is_none() {
        return;
    }
    thread_local! {
        static WATCHED_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if !WATCHED_HERE.with(|w| w.replace(true)) {
        watch_this(name);
    }
}
