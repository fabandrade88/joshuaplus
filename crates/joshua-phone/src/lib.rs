//! The bridge between Joshua+ and the parts of a phone's system that Rust
//! cannot reach without `unsafe`: the lock screen, the audio session, the share
//! sheet and folders of other apps. On an iPhone the Swift code in `ios/` talks
//! to them, on Android the Kotlin code in `android/`.
//!
//! It is a Tauri plugin, and Tauri does the crossing: arguments and answers
//! travel as JSON. The interface has no permission to call it; only the app's
//! own Rust code does (`app/src-tauri/src/native.rs`), and that is also where
//! every command and its answer is described.
#![forbid(unsafe_code)]
#![cfg(any(target_os = "ios", target_os = "android"))]

use serde::Serialize;
use serde::de::DeserializeOwned;
use tauri::plugin::mobile::PluginInvokeError;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Runtime};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_joshua_phone);

/// The phone's side. Managed by the app once the plugin is registered.
#[derive(Debug)]
pub struct Phone<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Phone<R> {
    /// Calls a method of `PhonePlugin.swift` or `PhonePlugin.kt` and waits for
    /// its answer. Never call it from the main thread, which the phone needs to
    /// answer.
    ///
    /// # Errors
    /// What the phone rejected, with its code, or a failure of the bridge.
    pub fn call<T: DeserializeOwned>(&self, command: &str, arguments: impl Serialize) -> Result<T, PluginInvokeError> {
        self.0.run_mobile_plugin(command, arguments)
    }
}

/// The plugin, to be added to the app before its window opens.
#[must_use]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("joshua-phone")
        .setup(|app, api| {
            #[cfg(target_os = "ios")]
            let phone = api.register_ios_plugin(init_plugin_joshua_phone)?;
            #[cfg(target_os = "android")]
            let phone = api.register_android_plugin("app.joshuaplus.phone", "PhonePlugin")?;
            app.manage(Phone(phone));
            Ok(())
        })
        .build()
}
