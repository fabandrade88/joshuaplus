//! The bridge between Joshua+ and the Swift code in `ios/`, which talks to
//! the parts of iOS that Rust cannot reach without `unsafe`: the lock screen,
//! the audio session, the share sheet and folders of other apps.
//!
//! It is a Tauri plugin, and Tauri does the crossing: arguments and answers
//! travel as JSON. The interface has no permission to call it; only the app's
//! own Rust code does (`app/src-tauri/src/native.rs`), and that is also where
//! every command and its answer is described.
#![forbid(unsafe_code)]
#![cfg(target_os = "ios")]

use serde::Serialize;
use serde::de::DeserializeOwned;
use tauri::plugin::mobile::PluginInvokeError;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Runtime};

tauri::ios_plugin_binding!(init_plugin_joshua_phone);

/// The Swift side. Managed by the app once the plugin is registered.
#[derive(Debug)]
pub struct Phone<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Phone<R> {
    /// Calls a method of `PhonePlugin.swift` and waits for its answer. Never
    /// call it from the main thread, which Swift needs to answer.
    ///
    /// # Errors
    /// What Swift rejected, with its code, or a failure of the bridge.
    pub fn call<T: DeserializeOwned>(&self, command: &str, arguments: impl Serialize) -> Result<T, PluginInvokeError> {
        self.0.run_mobile_plugin(command, arguments)
    }
}

/// The plugin, to be added to the app before its window opens.
#[must_use]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("joshua-phone")
        .setup(|app, api| {
            app.manage(Phone(api.register_ios_plugin(init_plugin_joshua_phone)?));
            Ok(())
        })
        .build()
}
