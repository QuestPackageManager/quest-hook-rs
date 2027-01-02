mod common;

use bs_cordl::{NoteController, NoteData, SceneManager};
use quest_hook::hook;
use quest_hook::libil2cpp::{ByRef, Gc, Il2CppObject, Il2CppString};
use tracing::debug;

/// Stands in for the `bs_cordl` crate, with methods of the same shape as the
/// ones it generates. Some of the methods are made up
#[allow(dead_code, non_snake_case)]
mod bs_cordl {
    use quest_hook::libil2cpp::{
        unsafe_impl_reference_type, Gc, Il2CppObject, Il2CppString, RefType, Result, Type, Void,
    };

    #[repr(C)]
    pub struct NoteData {
        object: Il2CppObject,
    }
    unsafe_impl_reference_type!(in quest_hook::libil2cpp for NoteData.object => ""."NoteData");

    #[repr(C)]
    pub struct NoteController {
        object: Il2CppObject,
    }
    unsafe_impl_reference_type!(in quest_hook::libil2cpp for NoteController.object => ""."NoteController");

    impl NoteController {
        pub fn Init(&mut self, noteData: Gc<NoteData>, uniformScale: f32) -> Result<Void> {
            self.as_object_mut()
                .invoke("Init", (noteData, uniformScale))
        }
        pub fn HandleNoteDidStartJump(&mut self, noteData: Gc<NoteData>) -> Result<Void> {
            self.as_object_mut()
                .invoke("HandleNoteDidStartJump", (noteData,))
        }
        // `ref float GetScale()` in C#
        pub fn GetScale(&mut self) -> Result<f32> {
            self.as_object_mut().invoke("GetScale", ())
        }
    }

    #[repr(C)]
    pub struct SceneManager {
        object: Il2CppObject,
    }
    unsafe_impl_reference_type!(in quest_hook::libil2cpp for SceneManager.object => UnityEngine.SceneManagement.SceneManager);

    impl SceneManager {
        // overloads get a suffix, as Rust doesn't have them
        pub fn LoadScene_Il2CppString1(sceneName: Gc<Il2CppString>) -> Result<Void> {
            Self::class().invoke("LoadScene", (sceneName,))
        }
    }
}

// The types are checked against `NoteController::Init` at compile time.
// Declaring `note_data` as a `Gc<Il2CppString>` or leaving out `uniform_scale`
// is an error. `Gc<NoteData>` would do as well as `&mut NoteData`.
#[hook(NoteController::Init)]
fn note_init(this: &mut NoteController, note_data: &mut NoteData, uniform_scale: f32) {
    debug!("note scale: {uniform_scale}");
    note_init.original(this, note_data, uniform_scale);
}

// `method` gives the C# name when the Rust one is different
#[hook(SceneManager::LoadScene_Il2CppString1, method = "LoadScene")]
fn load_scene(scene_name: Gc<Il2CppString>) {
    load_scene.original(scene_name);
}

// `#[untyped]` leaves one parameter out of the check
#[hook(NoteController::HandleNoteDidStartJump)]
fn did_start_jump(this: &mut NoteController, #[untyped] note_data: Gc<Il2CppObject>) {
    did_start_jump.original(this, note_data);
}

// `untyped_return` leaves out the return type. Bindings return a copy of what a
// C# `ref` points to, while a hook has to return the `ref` itself
#[hook(NoteController::GetScale, untyped_return)]
fn get_scale(this: &mut NoteController) -> ByRef<f32> {
    get_scale.original(this)
}

// `unchecked` turns the check off, so the bindings don't need the method
#[hook(NoteController::ManualUpdate, unchecked)]
fn manual_update(this: &mut NoteController) {
    manual_update.original(this);
}

#[no_mangle]
pub extern "C" fn setup() {
    quest_hook::setup_log("typed hook");
    common::set_hook_backend();
}

#[no_mangle]
pub extern "C" fn load() {
    note_init.install().unwrap();
    load_scene.install().unwrap();
    did_start_jump.install().unwrap();
    get_scale.install().unwrap();
    manual_update.install().unwrap();
}
