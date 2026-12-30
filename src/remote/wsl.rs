
use std::process::Command;

use super::WslTarget;

pub fn available() -> bool {
    cfg!(windows)
}

pub fn distros() -> Vec<String> {
    if !available() {
        return Vec::new();
    }
    let Ok(out) = crate::proc::command("wsl.exe").args(["-l", "-q"]).output() else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    decode_utf16(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

fn decode_utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
    String::from_utf16_lossy(&units).trim_start_matches('\u{feff}').to_string()
}

pub fn home_dir(distro: &str) -> Option<String> {
    let out = crate::proc::command("wsl.exe")
        .args(["-d", distro, "--exec", "sh", "-c", "echo $HOME"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let home = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!home.is_empty()).then_some(home)
}

pub fn list_dirs(distro: &str, path: &str) -> Vec<String> {
    let out = crate::proc::command("wsl.exe")
        .args(["-d", distro, "--exec", "sh", "-c", r#"cd "$1" || exit 1; shift; ls -1pa"#, "--", path])
        .output();
    let Ok(out) = out else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.ends_with('/'))
        .map(|l| l.trim_end_matches('/').to_string())
        .filter(|l| l != "." && l != "..")
        .collect()
}

pub fn shell_command(target: &WslTarget, cwd: &str, line: &str) -> Command {
    // Without a probed shell, prefer bash but degrade to sh so bash-less distros still run.
    let script = if target.shell.is_empty() {
        r#"cd "$1" || exit 1; shift; exec 3>&2; if [ -x /bin/bash ]; then exec '/bin/bash' -ic 'exec 2>&3 3>&-; eval "$1"' -- "$1" 2>/dev/null; else exec '/bin/sh' -ic 'exec 2>&3 3>&-; eval "$1"' -- "$1" 2>/dev/null; fi"#.to_string()
    } else {
        format!(r#"cd "$1" || exit 1; shift; exec 3>&2; exec '{}' -ic 'exec 2>&3 3>&-; eval "$1"' -- "$1" 2>/dev/null"#, target.shell)
    };
    let mut cmd = crate::proc::command("wsl.exe");
    cmd.args(["-d", &target.distro, "--exec", "sh", "-c", &script, "--", cwd, line]);
    cmd
}

// Reads the distro default shell once per workspace, like open_folder callers do for home_dir.
pub fn user_shell(distro: &str) -> String {
    if !available() {
        return String::new();
    }
    let out = crate::proc::command("wsl.exe")
        .args(["-d", distro, "--exec", "sh", "-c", "s=$(getent passwd \"$(id -un)\" 2>/dev/null | cut -d: -f7); [ -n \"$s\" ] && [ -x \"$s\" ] && printf '%s' \"$s\""])
        .output();
    let Ok(out) = out else { return String::new() };
    if !out.status.success() {
        return String::new();
    }
    valid_shell(String::from_utf8_lossy(&out.stdout).trim())
}

fn valid_shell(shell: &str) -> String {
    // Only shells the POSIX inner script supports (-ic, eval) may run the line; fish/csh would break it.
    let base = shell.rsplit('/').next().unwrap_or("");
    let ok = shell.starts_with('/')
        && !shell.is_empty()
        && !shell.contains('\'')
        && !shell.chars().any(|c| c.is_whitespace() || c.is_control())
        && matches!(base, "bash" | "zsh" | "sh" | "dash");
    if ok { shell.to_string() } else { String::new() }
}

pub fn program_command(target: &WslTarget, cwd: &str, program: &str, args: &[&str]) -> Command {
    let mut cmd = crate::proc::command("wsl.exe");
    cmd.args(["-d", &target.distro, "--exec", "sh", "-c", r#"cd "$1" || exit 1; shift; exec "$@""#, "--", cwd, program]);
    cmd.args(args);
    cmd
}

pub fn program_command_env(target: &WslTarget, cwd: &str, env: &[(&str, &str)], program: &str, args: &[&str]) -> Command {
    let mut exports = String::new();
    for (k, v) in env {
        exports.push_str(&format!("export {k}='{v}'; "));
    }
    let script = format!(r#"cd "$1" || exit 1; shift; {exports}exec "$@""#);
    let mut cmd = crate::proc::command("wsl.exe");
    cmd.args(["-d", &target.distro, "--exec", "sh", "-c", &script, "--", cwd, program]);
    cmd.args(args);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_distro_list_is_utf16() {
        let bytes = [0x55, 0x00, 0x62, 0x00, 0x75, 0x00, 0x6e, 0x00, 0x74, 0x00, 0x75, 0x00, 0x0d, 0x00, 0x0a, 0x00];
        assert_eq!(decode_utf16(&bytes), "Ubuntu\r\n");
    }

    #[test]
    fn a_line_runs_through_the_interactive_user_shell() {
        let t = WslTarget {
            distro: "Ubuntu".into(),
            linux_root: "/home/me".into(),
            unc_root: Default::default(),
            shell: "/bin/zsh".into(),
        };
        let cmd = shell_command(&t, "/home/me", "ls -la");
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[0..5], ["-d", "Ubuntu", "--exec", "sh", "-c"]);
        assert_eq!(args[5], r#"cd "$1" || exit 1; shift; exec 3>&2; exec '/bin/zsh' -ic 'exec 2>&3 3>&-; eval "$1"' -- "$1" 2>/dev/null"#);
        assert_eq!(args[6..], ["--", "/home/me", "ls -la"]);
    }

    #[test]
    fn a_line_falls_back_to_bash_or_sh_without_a_user_shell() {
        let t = WslTarget {
            distro: "Ubuntu".into(),
            linux_root: "/home/me".into(),
            unc_root: Default::default(),
            shell: String::new(),
        };
        let cmd = shell_command(&t, "/home/me", "ls -la");
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(
            args[5],
            r#"cd "$1" || exit 1; shift; exec 3>&2; if [ -x /bin/bash ]; then exec '/bin/bash' -ic 'exec 2>&3 3>&-; eval "$1"' -- "$1" 2>/dev/null; else exec '/bin/sh' -ic 'exec 2>&3 3>&-; eval "$1"' -- "$1" 2>/dev/null; fi"#
        );
        assert_eq!(args[6..], ["--", "/home/me", "ls -la"]);
    }

    #[test]
    fn only_absolute_linux_shells_pass_validation() {
        assert_eq!(valid_shell("/bin/bash"), "/bin/bash");
        assert_eq!(valid_shell("/usr/bin/bash"), "/usr/bin/bash");
        assert_eq!(valid_shell("/bin/zsh"), "/bin/zsh");
        assert_eq!(valid_shell("/usr/bin/zsh"), "/usr/bin/zsh");
        assert_eq!(valid_shell("/bin/sh"), "/bin/sh");
        assert_eq!(valid_shell("/usr/bin/sh"), "/usr/bin/sh");
        assert_eq!(valid_shell("/bin/dash"), "/bin/dash");
        assert_eq!(valid_shell("/usr/bin/fish"), "");
        assert_eq!(valid_shell("/bin/csh"), "");
        assert_eq!(valid_shell("/bin/tcsh"), "");
        assert_eq!(valid_shell("/bin/bash.exe"), "");
        assert_eq!(valid_shell("/opt/my bin/bash"), "");
        assert_eq!(valid_shell("/bin/ba'sh"), "");
        assert_eq!(valid_shell("   "), "");
        assert_eq!(valid_shell("C:\\Windows\\System32\\cmd.exe"), "");
        assert_eq!(valid_shell("/mnt/c/Windows/System32/npm.cmd"), "");
        assert_eq!(valid_shell("npm"), "");
        assert_eq!(valid_shell(""), "");
    }

    #[test]
    fn a_program_keeps_its_arguments() {
        let t = WslTarget {
            distro: "Ubuntu".into(),
            linux_root: "/home/me".into(),
            unc_root: Default::default(),
            shell: String::new(),
        };
        let cmd = program_command(&t, "/home/me", "git", &["status", "--porcelain"]);
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[6..], ["--", "/home/me", "git", "status", "--porcelain"]);
    }

    #[test]
    fn environment_is_exported_inside_the_distro() {
        let t = WslTarget {
            distro: "Ubuntu".into(),
            linux_root: "/home/me".into(),
            unc_root: Default::default(),
            shell: String::new(),
        };
        let cmd = program_command_env(&t, "/home/me", &[("GIT_TERMINAL_PROMPT", "0")], "git", &["status"]);
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args[5].contains("export GIT_TERMINAL_PROMPT='0';"), "{}", args[5]);
        assert_eq!(args[6..], ["--", "/home/me", "git", "status"]);
    }
}
