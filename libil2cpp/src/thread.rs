//! Helpers for running Rust code on native threads that talk to il2cpp.
//!
//! Attaching a thread registers it with il2cpp's GC so the GC can scan its
//! stack for references when deciding what's still reachable. A thread that
//! isn't attached is invisible to that scan: a GC-managed object referenced
//! only from a local on such a thread (a [`Gc<T>`](crate::Gc) held in a
//! local, say) can be collected out from under it while a collection runs
//! concurrently. Threads Unity itself spawns (the main thread, Unity
//! job-system workers, ...) are already attached; a thread *you* spawn
//! (`std::thread::spawn`, a native callback arriving on some other
//! library's thread, ...) is not, and should attach first if it's going to
//! hold GC references across a potential collection. Ports beatsaber-hook's
//! `threading.hpp`.
//!
//! Unlike upstream's `attach_thread`, this only attaches to **il2cpp**. A
//! thread which calls into JNI has to be attached to the JVM as well, with
//! [`attach_jvm`] and the `JavaVM` the mod loader provides.
//!
//! See [`run_attached`] for an `.await`-able equivalent of [`spawn_attached`].

use std::ffi::c_void;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::pin::Pin;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread::{self, JoinHandle};

use crate::raw;

/// RAII guard produced by [`attach`] - if `attach` is what attached the
/// thread, detaches it when dropped (including when unwinding from a panic).
pub struct AttachedThread {
    thread: Option<&'static mut raw::Il2CppThread>,
}

impl Drop for AttachedThread {
    fn drop(&mut self) {
        if let Some(thread) = &self.thread {
            unsafe { raw::thread_detach(thread) };
        }
    }
}

/// Attaches the current thread to the il2cpp runtime, returning a guard
/// that detaches it again on drop. A thread which is already attached, such
/// as Unity's main thread, is left attached
///
/// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/threading.hpp#L36-L45>
///
/// # Safety
/// Guards for nested calls on one thread must be dropped in the reverse
/// order of the calls, as only the first of them detaches.
pub unsafe fn attach() -> AttachedThread {
    if unsafe { raw::thread_current() }.is_some() {
        return AttachedThread { thread: None };
    }
    let domain = unsafe { raw::domain_get() };
    let thread = unsafe { raw::thread_attach(domain) }.expect("il2cpp_thread_attach returned null");
    AttachedThread {
        thread: Some(thread),
    }
}

/// The functions every `JavaVM` starts with a pointer to
/// (`JNIInvokeInterface`)
#[repr(C)]
struct JniInvokeInterface {
    reserved: [*mut c_void; 3],
    destroy_java_vm: *const c_void,
    attach_current_thread:
        unsafe extern "system" fn(vm: *mut c_void, env: *mut *mut c_void, args: *mut c_void) -> i32,
    detach_current_thread: unsafe extern "system" fn(vm: *mut c_void) -> i32,
    get_env: unsafe extern "system" fn(vm: *mut c_void, env: *mut *mut c_void, version: i32) -> i32,
}

const JNI_VERSION_1_6: i32 = 0x0001_0006;

/// RAII guard produced by [`attach_jvm`] - if `attach_jvm` is what attached the
/// thread, detaches it when dropped (including when unwinding from a panic).
pub struct JvmThread {
    vm: *mut c_void,
    env: NonNull<c_void>,
    detach: bool,
}

impl JvmThread {
    /// The thread's `JNIEnv *`. Only valid on this thread, and until this is
    /// dropped
    pub fn env(&self) -> *mut c_void {
        self.env.as_ptr()
    }
}

impl Drop for JvmThread {
    fn drop(&mut self) {
        if self.detach {
            // SAFETY: `attach_jvm`'s caller made sure that the VM is valid, and
            // this can't have left the thread it attached, as it isn't `Send`
            unsafe { (jni_functions(self.vm).detach_current_thread)(self.vm) };
        }
    }
}

/// # Safety
/// `vm` must point to a valid `JavaVM`
unsafe fn jni_functions<'a>(vm: *mut c_void) -> &'a JniInvokeInterface {
    unsafe { &**vm.cast::<*const JniInvokeInterface>() }
}

/// Attaches the current thread to a JVM, given its `JavaVM *`, returning a
/// guard that detaches it again on drop. Returns the JNI error code if that
/// fails. A thread which is already attached is left attached
///
/// This is independent of [`attach`]: a thread which uses both il2cpp and JNI
/// needs both.
///
/// # Safety
/// `vm` must point to a valid `JavaVM`, and guards for nested calls on one
/// thread must be dropped in the reverse order of the calls, as only the first
/// of them detaches.
pub unsafe fn attach_jvm(vm: *mut c_void) -> Result<JvmThread, i32> {
    let functions = unsafe { jni_functions(vm) };
    let mut env = std::ptr::null_mut();
    // This only succeeds if the thread is attached
    let attached = unsafe { (functions.get_env)(vm, &mut env, JNI_VERSION_1_6) } == 0;
    if !attached {
        let status =
            unsafe { (functions.attach_current_thread)(vm, &mut env, std::ptr::null_mut()) };
        if status != 0 {
            return Err(status);
        }
    }
    Ok(JvmThread {
        vm,
        env: NonNull::new(env).expect("the JVM returned a null JNIEnv"),
        detach: !attached,
    })
}

/// Runs `f` with the current thread attached to il2cpp for the duration,
/// detaching again once `f` returns (or panics) - see [`attach`].
///
/// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/threading.hpp#L57-L65>
///
/// # Safety
/// Same as [`attach`].
pub unsafe fn attached_invoke<F, T>(f: F) -> T
where
    F: FnOnce() -> T,
{
    let _guard = unsafe { attach() };
    f()
}

/// Spawns a new OS thread that attaches itself to il2cpp before running
/// `f` and detaches again before exiting - the safe, ergonomic entry point
/// built on [`attached_invoke`] (safe because the one guard it creates is
/// dropped when `f` is done).
///
/// See [`run_attached`] for a version that returns an `.await`-able
/// [`Future`] instead of a [`JoinHandle`].
///
/// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/threading.hpp#L81-L101>
pub fn spawn_attached<F, T>(f: F) -> JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    thread::spawn(move || unsafe { attached_invoke(f) })
}

/// Runs `f` on a new OS thread like [`spawn_attached`] does, returning a
/// [`Future`] of its result. It starts right away, and runs to the end even if
/// the future is dropped.
///
/// The future works with any async runtime. If `f` panics, so does awaiting it.
///
/// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/threading.hpp>
pub fn run_attached<F, T>(f: F) -> AttachedTask<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    // SAFETY: the one guard this creates is dropped when `f` is done
    run(move || unsafe { attached_invoke(f) })
}

/// Result of a closure on another thread, see [`run_attached`]
#[must_use = "the closure runs either way, but nothing waits for it"]
pub struct AttachedTask<T>(Arc<Mutex<TaskState<T>>>);

struct TaskState<T> {
    result: Option<thread::Result<T>>,
    waker: Option<Waker>,
}

fn run<F, T>(f: F) -> AttachedTask<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let task = AttachedTask(Arc::new(Mutex::new(TaskState {
        result: None,
        waker: None,
    })));
    let state = Arc::clone(&task.0);
    thread::spawn(move || {
        // Unwinding is resumed by whoever awaits the task
        let result = catch_unwind(AssertUnwindSafe(f));
        let mut state = lock(&state);
        state.result = Some(result);
        let waker = state.waker.take();
        drop(state);
        if let Some(waker) = waker {
            waker.wake();
        }
    });
    task
}

/// The state is only ever replaced as a whole, so it's fine after a panic
fn lock<T>(state: &Mutex<TaskState<T>>) -> MutexGuard<'_, TaskState<T>> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T> Future for AttachedTask<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut state = lock(&self.0);
        match state.result.take() {
            Some(result) => {
                drop(state);
                Poll::Ready(result.unwrap_or_else(|panic| resume_unwind(panic)))
            }
            None => {
                state.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::sync::mpsc;
    use std::task::Wake;

    use super::*;

    #[test]
    fn jvm_is_detached_only_by_what_attached_it() {
        #[repr(C)]
        struct FakeVm {
            functions: *const JniInvokeInterface,
            attached: bool,
            error: i32,
        }
        const ENV: *mut c_void = NonNull::dangling().as_ptr();

        unsafe extern "system" fn attach(
            vm: *mut c_void,
            env: *mut *mut c_void,
            _: *mut c_void,
        ) -> i32 {
            let vm = unsafe { &mut *vm.cast::<FakeVm>() };
            assert!(!vm.attached);
            if vm.error == 0 {
                vm.attached = true;
                unsafe { *env = ENV };
            }
            vm.error
        }
        unsafe extern "system" fn detach(vm: *mut c_void) -> i32 {
            unsafe { (*vm.cast::<FakeVm>()).attached = false };
            0
        }
        unsafe extern "system" fn get_env(vm: *mut c_void, env: *mut *mut c_void, _: i32) -> i32 {
            if !unsafe { &*vm.cast::<FakeVm>() }.attached {
                return -2;
            }
            unsafe { *env = ENV };
            0
        }

        let functions = JniInvokeInterface {
            reserved: [std::ptr::null_mut(); 3],
            destroy_java_vm: std::ptr::null(),
            attach_current_thread: attach,
            detach_current_thread: detach,
            get_env,
        };
        let vm = &raw mut *Box::leak(Box::new(FakeVm {
            functions: &functions,
            attached: false,
            error: 0,
        }));
        let attached = || unsafe { (*vm).attached };

        unsafe {
            let outer = attach_jvm(vm.cast()).unwrap();
            assert_eq!(outer.env(), ENV);
            drop(attach_jvm(vm.cast()).unwrap());
            assert!(attached());
            drop(outer);
            assert!(!attached());

            (*vm).error = -4;
            assert_eq!(attach_jvm(vm.cast()).err(), Some(-4));
        }
    }

    struct Unpark(thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Arc::new(Unpark(thread::current())).into();
        let mut future = pin!(future);
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
                return output;
            }
            thread::park();
        }
    }

    #[test]
    fn task_gives_the_result() {
        assert_eq!(block_on(run(|| 42)), 42);
    }

    #[test]
    fn task_wakes_a_waiting_future() {
        let (send, receive) = mpsc::channel();
        let mut task = run(move || receive.recv().unwrap());
        let waker = Arc::new(Unpark(thread::current())).into();
        let first = Pin::new(&mut task).poll(&mut Context::from_waker(&waker));
        assert!(first.is_pending());
        send.send(7).unwrap();
        assert_eq!(block_on(task), 7);
    }

    #[test]
    #[should_panic(expected = "in the task")]
    fn task_passes_on_a_panic() {
        block_on(run(|| panic!("in the task")));
    }
}
