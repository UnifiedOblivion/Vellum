//! The sandbox build: a second Vellum that can run beside the installed one, for development and
//! for measuring. It exists only when the crate is compiled with `--features sandbox`. Release
//! builds never enable that feature, so in them every switch below is a compile-time constant
//! and nothing here can be turned on at run time.
//!
//! A sandbox build:
//! - has its own app identifier (`app.vellum.sandbox`, set by build.rs), so its single-instance
//!   lock and its WebView2 profile are separate from the installed app's;
//! - keeps its data in `%APPDATA%\Vellum Sandbox` and its keys under a separate Credential
//!   Manager name, and never reads or writes the real ones;
//! - never registers itself to start with Windows and never checks for or installs updates;
//! - installs no keyboard hook and sends no keystrokes to other apps, because the installed
//!   Vellum already owns the shortcuts and two hooks would both catch them. Setting
//!   `VELLUM_SANDBOX_HOTKEYS=1` turns them on, for use only while the installed app is closed.

/// True only in a build made with `--features sandbox`.
pub const ON: bool = cfg!(feature = "sandbox");

/// The identifier build.rs gives a sandbox build. `run` refuses to start a sandbox build that
/// carries any other, before it can reach the installed app's single-instance lock.
pub const IDENTIFIER: &str = "app.vellum.sandbox";

/// The folder under %APPDATA% that holds settings, history and logs.
pub const fn data_folder() -> &'static str {
    if ON {
        "Vellum Sandbox"
    } else {
        "Vellum"
    }
}

/// The Credential Manager service name the API keys are stored under.
pub const fn credential_service() -> &'static str {
    data_folder()
}

/// Whether this process may hook the keyboard and send keystrokes to other apps.
pub fn keys() -> bool {
    !ON || std::env::var("VELLUM_SANDBOX_HOTKEYS").is_ok_and(|v| v == "1")
}

/// What an assistant tool answers when it would click, scroll or press keys in another app.
pub const NO_INPUT: &str = "This is a sandbox build of Vellum, which does not click or type in other apps.";

/// Whether this process may change the machine outside its own folder: the start-with-Windows
/// entry and the updater.
pub const fn system() -> bool {
    !ON
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_build_is_never_a_sandbox() {
        if !ON {
            assert_eq!(data_folder(), "Vellum");
            assert!(keys());
            assert!(system());
        }
    }

    #[test]
    fn a_sandbox_build_keeps_out_of_the_real_folder() {
        if ON {
            assert_ne!(data_folder(), "Vellum");
            assert_ne!(credential_service(), "Vellum");
            assert!(!system());
            assert!(crate::settings::data_dir().ends_with("Vellum Sandbox"));
        }
    }

    /// Fills the sandbox history with made-up dictations, so a sandbox build has something to
    /// draw. Refuses to run in a normal build. `cargo test --features sandbox --lib sandbox::tests::seed -- --ignored`
    #[test]
    #[ignore = "writes made-up history into the sandbox folder"]
    fn seed() {
        assert!(ON, "seeding is for sandbox builds only");
        let dir = crate::settings::data_dir();
        assert!(dir.ends_with("Vellum Sandbox"));
        crate::history::seed_made_up(&dir.join("history.db"));
        let mut s = crate::settings::Settings::default();
        s.onboarded = true;
        s.launch_at_login = false;
        crate::settings::save(&s).expect("save sandbox settings");
    }
}
