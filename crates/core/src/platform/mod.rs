use crate::models::PostQueueAction;
use std::path::{Path, PathBuf};
use url::Url;

const MIRROR_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "huggingface.co",
];

pub fn rewrite_mirror_url(url: &str, mirror_prefix: &str) -> String {
    let prefix = mirror_prefix.trim();
    if prefix.is_empty() {
        return url.to_string();
    }
    let Ok(parsed) = Url::parse(url) else {
        return url.to_string();
    };
    let Some(host) = parsed.host_str() else {
        return url.to_string();
    };
    if !MIRROR_HOSTS
        .iter()
        .any(|h| host.eq_ignore_ascii_case(h))
    {
        return url.to_string();
    }
    let normalized_prefix = if prefix.ends_with('/') {
        prefix.to_string()
    } else {
        format!("{prefix}/")
    };
    format!("{normalized_prefix}{url}")
}

/// Searches `{app_data_dir}/bin/{name}` first, then system PATH.
pub fn find_binary(name: &str, app_data_dir: Option<&Path>) -> Option<PathBuf> {
    let candidates: Vec<String> = if cfg!(windows) {
        if name.ends_with(".exe") || name.ends_with(".cmd") || name.ends_with(".bat") {
            vec![name.to_string()]
        } else {
            vec![
                format!("{name}.exe"),
                format!("{name}.cmd"),
                format!("{name}.bat"),
            ]
        }
    } else {
        vec![name.to_string()]
    };

    if let Some(dir) = app_data_dir {
        let bin_dir = dir.join("bin");
        for exe in &candidates {
            let bundled = bin_dir.join(exe);
            if bundled.is_file() {
                return Some(bundled);
            }
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for entry in std::env::split_paths(&path_var) {
        for exe in &candidates {
            let candidate = entry.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Executes OS power actions (Sleep/Hibernate/Shutdown). `ExitApp` is handled by desktop host.
pub fn execute_os_power_action(action: PostQueueAction) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match action {
            PostQueueAction::Shutdown => {
                Command::new("shutdown")
                    .args(["/s", "/t", "30", "/c", "VelocityDM queue completed"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()?;
            }
            PostQueueAction::Hibernate => {
                Command::new("shutdown")
                    .args(["/h"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()?;
            }
            PostQueueAction::Sleep => {
                Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()?;
            }
            PostQueueAction::None | PostQueueAction::ExitApp => {}
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = action;
        Ok(())
    }
}
