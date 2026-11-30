//! The `dealsonar-radar` command for local agents (Claude Code, Codex, ...) and the skill that
//! teaches it, both written under `<data_dir>/agent-cli/` at every start:
//!
//! - `bin/dealsonar-radar` (and `dealsonar-radar.cmd` on Windows): a launcher that runs the
//!   bundled native host with `--agent-cli`, with this install's data folder and IPC endpoint set,
//!   so the command reaches the running app whatever the agent's environment is.
//! - `skills/dealsonar-radar/SKILL.md`: the steps, with the launcher's absolute path filled in.
//!
//! They are rewritten at every start because they hold the paths of this copy of DealSonar:
//! after an update or a move they point at the new binary. Writes happen only when the content
//! changed, through a temporary file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use dealsonar_protocol::agent::{
    AGENT_CLI_COMMAND, AGENT_CLI_DIR, AGENT_CLI_FLAG, AGENT_SKILL_NAME,
};
use dealsonar_protocol::ipc::{IpcEndpoint, DEALSONAR_IPC_PATH_ENV};
use dealsonar_protocol::new_ulid;

const SKILL_TEMPLATE: &str = include_str!("agent_cli_skill.md");
const DATA_DIR_ENV: &str = "DEALSONAR_DATA_DIR";

/// Where the agent command and its skill live for a data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCliPaths {
    /// The sh launcher agents run (Git Bash runs it on Windows too).
    pub command: PathBuf,
    /// `SKILL.md`; its folder is what a person links into their agent's skills.
    pub skill: PathBuf,
}

pub fn agent_cli_paths(data_dir: &Path) -> AgentCliPaths {
    let root = data_dir.join(AGENT_CLI_DIR);
    AgentCliPaths {
        command: root.join("bin").join(AGENT_CLI_COMMAND),
        skill: root.join("skills").join(AGENT_SKILL_NAME).join("SKILL.md"),
    }
}

/// Writes the launchers and the skill for this install; unchanged files are left alone.
pub(crate) fn install_agent_cli(
    data_dir: &Path,
    native_host: &Path,
    ipc: &IpcEndpoint,
) -> io::Result<AgentCliPaths> {
    let paths = agent_cli_paths(data_dir);
    let windows = cfg!(windows);
    let launcher = Launcher {
        native_host,
        data_dir,
        ipc: ipc.as_path(),
    };
    write_if_changed(&paths.command, &launcher.sh(windows), true)?;
    if windows {
        let cmd = paths
            .command
            .with_file_name(format!("{AGENT_CLI_COMMAND}.cmd"));
        write_if_changed(&cmd, &launcher.cmd(), false)?;
    }
    write_if_changed(
        &paths.skill,
        &skill_markdown(&paths.command, windows),
        false,
    )?;
    Ok(paths)
}

struct Launcher<'a> {
    native_host: &'a Path,
    data_dir: &'a Path,
    ipc: &'a Path,
}

impl Launcher<'_> {
    /// sh launcher. On Windows the executable path takes forward slashes for Git Bash; the
    /// environment values stay as Windows paths, since the native host reads them.
    fn sh(&self, windows: bool) -> String {
        let exe = self.native_host.to_string_lossy();
        let exe = if windows {
            exe.replace('\\', "/")
        } else {
            exe.into_owned()
        };
        format!(
            "#!/bin/sh\n# Written by DealSonar at every start; edits are replaced.\n\
             export {DATA_DIR_ENV}={}\nexport {DEALSONAR_IPC_PATH_ENV}={}\nexec {} {AGENT_CLI_FLAG} \"$@\"\n",
            sh_quote(&self.data_dir.to_string_lossy()),
            sh_quote(&self.ipc.to_string_lossy()),
            sh_quote(&exe),
        )
    }

    /// cmd.exe launcher for agents that run commands through cmd or PowerShell.
    fn cmd(&self) -> String {
        format!(
            "@echo off\r\nrem Written by DealSonar at every start; edits are replaced.\r\nsetlocal\r\n\
             set \"{DATA_DIR_ENV}={}\"\r\nset \"{DEALSONAR_IPC_PATH_ENV}={}\"\r\n\"{}\" {AGENT_CLI_FLAG} %*\r\n\
             exit /b %ERRORLEVEL%\r\n",
            cmd_escape(&self.data_dir.to_string_lossy()),
            cmd_escape(&self.ipc.to_string_lossy()),
            cmd_escape(&self.native_host.to_string_lossy()),
        )
    }
}

/// The skill with the launcher's path, quoted for the agent's shell, in every example.
///
/// Line endings are normalised to `\n`: a Windows checkout can give the bundled template
/// `\r\n`, and the written skill should be the same on every platform.
fn skill_markdown(command: &Path, windows: bool) -> String {
    let path = command.to_string_lossy();
    let path = if windows {
        path.replace('\\', "/")
    } else {
        path.into_owned()
    };
    SKILL_TEMPLATE
        .replace("\r\n", "\n")
        .replace("{{command}}", &format!("\"{}\"", path.replace('"', "\\\"")))
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Inside a batch file `%` starts a variable; a literal one is `%%`. Windows paths have no `"`.
fn cmd_escape(value: &str) -> String {
    value.replace('%', "%%")
}

fn write_if_changed(path: &Path, content: &str, executable: bool) -> io::Result<()> {
    if fs::read(path).is_ok_and(|existing| existing == content.as_bytes()) {
        return Ok(());
    }
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no folder"))?;
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!(".write-{}", new_ulid()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(if executable { 0o755 } else { 0o644 });
    }
    #[cfg(not(unix))]
    let _ = executable;
    let result = (|| {
        options.open(&temporary)?.write_all(content.as_bytes())?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launcher<'a>(host: &'a Path, data: &'a Path, ipc: &'a Path) -> Launcher<'a> {
        Launcher {
            native_host: host,
            data_dir: data,
            ipc,
        }
    }

    #[test]
    fn sh_launcher_sets_this_install_and_passes_arguments() {
        let text = launcher(
            Path::new("/Applications/DealSonar.app/Contents/MacOS/dealsonar-native-host"),
            Path::new("/Users/an/Library/Application Support/DealSonar"),
            Path::new("/Users/an/Library/Application Support/DealSonar/ipc.sock"),
        )
        .sh(false);
        assert_eq!(
            text,
            "#!/bin/sh\n# Written by DealSonar at every start; edits are replaced.\n\
             export DEALSONAR_DATA_DIR='/Users/an/Library/Application Support/DealSonar'\n\
             export DEALSONAR_IPC_PATH='/Users/an/Library/Application Support/DealSonar/ipc.sock'\n\
             exec '/Applications/DealSonar.app/Contents/MacOS/dealsonar-native-host' --agent-cli \"$@\"\n"
        );
    }

    #[test]
    fn sh_quote_keeps_single_quotes() {
        assert_eq!(sh_quote("/home/o'neil/x"), r"'/home/o'\''neil/x'");
    }

    #[test]
    fn windows_launchers_keep_pipe_and_percent() {
        let host = Path::new(r"C:\Program Files\DealSonar\dealsonar-native-host.exe");
        let data = Path::new(r"C:\Users\An 100%\AppData\Roaming\DealSonar");
        let pipe = Path::new(r"\\.\pipe\dealsonar-an");
        let l = launcher(host, data, pipe);
        let sh = l.sh(true);
        assert!(sh.contains(r"export DEALSONAR_IPC_PATH='\\.\pipe\dealsonar-an'"));
        assert!(
            sh.contains("exec 'C:/Program Files/DealSonar/dealsonar-native-host.exe' --agent-cli")
        );
        let cmd = l.cmd();
        assert!(
            cmd.contains(r#"set "DEALSONAR_DATA_DIR=C:\Users\An 100%%\AppData\Roaming\DealSonar""#)
        );
        assert!(cmd
            .contains(r#""C:\Program Files\DealSonar\dealsonar-native-host.exe" --agent-cli %*"#));
        assert!(cmd.ends_with("exit /b %ERRORLEVEL%\r\n"));
    }

    #[test]
    fn skill_names_the_launcher_in_every_example() {
        let text = skill_markdown(
            Path::new("/data/DealSonar/agent-cli/bin/dealsonar-radar"),
            false,
        );
        assert!(text.starts_with("---\nname: dealsonar-radar\n"));
        assert!(!text.contains('\r'));
        assert!(!text.contains("{{command}}"));
        assert!(text.contains("\"/data/DealSonar/agent-cli/bin/dealsonar-radar\" interpret "));
        assert!(
            text.contains("\"/data/DealSonar/agent-cli/bin/dealsonar-radar\" prepare draft.json")
        );
    }

    #[test]
    fn install_writes_once_and_follows_a_moved_binary() {
        let temp = tempfile::tempdir().unwrap();
        let ipc = IpcEndpoint::from_path(temp.path().join("ipc.sock"));
        let paths =
            install_agent_cli(temp.path(), Path::new("/old/dealsonar-native-host"), &ipc).unwrap();
        assert_eq!(paths, agent_cli_paths(temp.path()));
        assert!(fs::read_to_string(&paths.command)
            .unwrap()
            .contains("'/old/dealsonar-native-host'"));
        // On Windows the skill names the launcher with forward slashes, for Git Bash.
        let launcher_in_skill = if cfg!(windows) {
            paths.command.to_string_lossy().replace('\\', "/")
        } else {
            paths.command.to_string_lossy().into_owned()
        };
        assert!(fs::read_to_string(&paths.skill)
            .unwrap()
            .contains(&launcher_in_skill));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&paths.command).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        let before = fs::metadata(&paths.command).unwrap().modified().unwrap();
        install_agent_cli(temp.path(), Path::new("/old/dealsonar-native-host"), &ipc).unwrap();
        assert_eq!(
            fs::metadata(&paths.command).unwrap().modified().unwrap(),
            before
        );

        install_agent_cli(temp.path(), Path::new("/new/dealsonar-native-host"), &ipc).unwrap();
        assert!(fs::read_to_string(&paths.command)
            .unwrap()
            .contains("'/new/dealsonar-native-host'"));
        let leftovers = fs::read_dir(paths.command.parent().unwrap())
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".write-")
            })
            .count();
        assert_eq!(leftovers, 0);
    }
}
