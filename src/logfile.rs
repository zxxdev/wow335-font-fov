//! Where the log goes: the client's own `Logs` folder next to Wow.exe when
//! there is one, otherwise next to Wow.exe as before. No folder is created.
//! No Win32 here, so the host's tests take it by #[path]
//! (tests/logfile.rs); lib.rs asks the file system.

/// The log's file name.
pub const NAME: &str = "wow-font-d3d9.log";

/// The folder next to Wow.exe where the client keeps its own logs.
pub const LOGS: &str = "Logs";

/// The folder the log goes in: `<exe_dir>\Logs` if `is_dir` says it is a
/// folder, else `exe_dir`. An unknown `exe_dir` ("") stays "": the
/// working directory, as before.
pub fn folder(exe_dir: &str, is_dir: impl Fn(&str) -> bool) -> String {
    if exe_dir.is_empty() {
        return String::new();
    }
    let logs = format!("{exe_dir}\\{LOGS}");
    if is_dir(&logs) {
        logs
    } else {
        exe_dir.to_string()
    }
}

/// `name` in `folder` ("" is the working directory).
pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}\\{name}")
    }
}

/// A file `name` (the log or its .old) an earlier version left next to
/// Wow.exe, to move into `folder` once: Some((from, to)) only if the log
/// now goes elsewhere, there is one next to Wow.exe (`exists`) and none in
/// `folder` yet.
pub fn move_old(
    exe_dir: &str,
    folder: &str,
    name: &str,
    exists: impl Fn(&str) -> bool,
) -> Option<(String, String)> {
    if exe_dir.is_empty() || folder == exe_dir {
        return None;
    }
    let from = join(exe_dir, name);
    let to = join(folder, name);
    (exists(&from) && !exists(&to)).then_some((from, to))
}
