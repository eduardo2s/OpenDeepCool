//! Cross-platform "start with the system" management, shared by the GUI toggle,
//! the CLI flags (`--enable-autostart` / `--disable-autostart`) and the Windows installer.
//!
//! - Windows: elevated Scheduled Task `OpenDeepCool` (logon trigger, no UAC prompt,
//!   no 72 h execution limit, keeps running on battery).
//! - Linux/other: XDG autostart entry `~/.config/autostart/opendeepcool.desktop`.

#[cfg(target_os = "windows")]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TASK_NAME: &str = "OpenDeepCool";

    fn schtasks(args: &[&str]) -> bool {
        Command::new("schtasks.exe")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    pub fn is_enabled() -> bool {
        schtasks(&["/query", "/tn", TASK_NAME])
    }

    pub fn set_enabled(enable: bool) -> bool {
        if !enable {
            return !is_enabled() || schtasks(&["/delete", "/tn", TASK_NAME, "/f"]);
        }

        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
            (Ok(d), Ok(u)) if !d.is_empty() && !u.is_empty() => format!("{d}\\{u}"),
            (_, Ok(u)) if !u.is_empty() => u,
            _ => return false,
        };
        let workdir = exe
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        // Task Scheduler XML (instead of plain `schtasks /create /sc onlogon`) so we can:
        // - remove the default 72 h ExecutionTimeLimit (would kill the tray app after 3 days)
        // - keep running on battery power (laptops)
        // - use normal priority (default task priority 7 = below normal)
        // - delay 10 s after logon so the taskbar / notification area is ready
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>OpenDeepCool - start minimized in the system tray at logon</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
      <Delay>PT10S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{cmd}</Command>
      <Arguments>--tray</Arguments>
      <WorkingDirectory>{wd}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#,
            user = xml_escape(&user),
            cmd = xml_escape(&exe.display().to_string()),
            wd = xml_escape(&workdir),
        );

        // schtasks expects UTF-16 LE with BOM for this declaration
        let mut bytes: Vec<u8> = vec![0xFF, 0xFE];
        for unit in xml.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let xml_path =
            std::env::temp_dir().join(format!("opendeepcool-task-{}.xml", std::process::id()));
        if std::fs::write(&xml_path, bytes).is_err() {
            return false;
        }
        let path_str = xml_path.display().to_string();
        let ok = schtasks(&["/create", "/tn", TASK_NAME, "/xml", &path_str, "/f"]);
        let _ = std::fs::remove_file(&xml_path);
        ok
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use std::path::PathBuf;

    fn autostart_path() -> Option<PathBuf> {
        let mut dir = dirs::config_dir()?;
        dir.push("autostart");
        dir.push("io.github.opendeepcool.App.desktop");
        Some(dir)
    }

    pub fn is_enabled() -> bool {
        autostart_path().map(|p| p.exists()).unwrap_or(false)
    }

    pub fn set_enabled(enable: bool) -> bool {
        let Some(path) = autostart_path() else {
            return false;
        };
        if !enable {
            return !path.exists() || std::fs::remove_file(&path).is_ok();
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=OpenDeepCool\nComment=DeepCool Digital & LP-Series Studio\nExec=\"{}\" --tray\nIcon=opendeepcool\nTerminal=false\nStartupWMClass=io.github.opendeepcool.App\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::write(&path, desktop).is_ok()
    }
}

pub use imp::{is_enabled, set_enabled};
