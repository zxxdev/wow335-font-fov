//! Where the log goes (src/logfile.rs).

use crate::logfile::{NAME, folder, join, move_old};

const EXE: &str = "C:\\Games\\WoW";
const LOGS: &str = "C:\\Games\\WoW\\Logs";

#[test]
fn a_logs_folder_next_to_the_exe_takes_the_log() {
    assert_eq!(folder(EXE, |p| p == LOGS), LOGS);
    assert_eq!(
        join(&folder(EXE, |p| p == LOGS), NAME),
        format!("{LOGS}\\{NAME}")
    );
}

#[test]
fn without_one_the_log_stays_next_to_the_exe() {
    assert_eq!(folder(EXE, |_| false), EXE);
    assert_eq!(join(EXE, NAME), format!("{EXE}\\{NAME}"));
}

#[test]
fn only_the_logs_folder_next_to_the_exe_is_asked_about() {
    let asked = std::cell::RefCell::new(Vec::new());
    folder(EXE, |p| {
        asked.borrow_mut().push(p.to_string());
        false
    });
    assert_eq!(*asked.borrow(), vec![LOGS.to_string()]);
}

#[test]
fn an_unknown_exe_folder_keeps_the_working_directory() {
    assert_eq!(folder("", |_| true), "");
    assert_eq!(join("", NAME), NAME);
    assert_eq!(move_old("", "", NAME, |_| true), None);
}

#[test]
fn an_old_log_next_to_the_exe_moves_in_once() {
    let old = format!("{EXE}\\{NAME}");
    let new = format!("{LOGS}\\{NAME}");
    assert_eq!(
        move_old(EXE, LOGS, NAME, |p| p == old),
        Some((old.clone(), new.clone()))
    );
    // One already in Logs: both stay where they are.
    assert_eq!(move_old(EXE, LOGS, NAME, |p| p == old || p == new), None);
    // Nothing next to the exe: nothing to move.
    assert_eq!(move_old(EXE, LOGS, NAME, |p| p == new), None);
}

#[test]
fn nothing_moves_when_the_log_stays_next_to_the_exe() {
    assert_eq!(move_old(EXE, EXE, NAME, |_| true), None);
}
