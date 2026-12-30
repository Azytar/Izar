use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use aura_core::Terminal;
use aura_pty::{Pty, PtySize};

#[test]
fn real_pty_output_and_input_reach_terminal_state() {
    let size = PtySize::new(40, 5).unwrap();
    let mut pty = Pty::spawn_command(
        Path::new("/bin/sh"),
        &[
            "-c",
            "printf '\\033[31mPTY_OUT\\033[0m\\n'; read line; stty size; printf '\\033[32m%s\\033[0m\\n' \"$line\"",
        ],
        size,
    )
    .expect("the Linux PTY should spawn /bin/sh");
    let mut terminal = Terminal::new(size.columns as usize, size.rows as usize).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut sent_input = false;
    let mut buffer = [0_u8; 1024];

    while Instant::now() < deadline {
        match pty.read(&mut buffer) {
            Ok(length) if length > 0 => {
                let replies = terminal.process(&buffer[..length]);
                if !replies.is_empty() {
                    let _ = pty.write(&replies);
                }
            }
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if !sent_input && row_text(&terminal, 0).starts_with("PTY_OUT") {
                    let new_size = PtySize::new(44, 5).unwrap();
                    pty.resize(new_size).unwrap();
                    terminal
                        .resize(new_size.columns as usize, new_size.rows as usize)
                        .unwrap();
                    pty.write(b"PTY_IN\n")
                        .expect("small PTY input fits in one write");
                    sent_input = true;
                }
                if pty.try_wait().unwrap().is_some() && sent_input {
                    match pty.read(&mut buffer) {
                        Ok(length) if length > 0 => {
                            terminal.process(&buffer[..length]);
                            continue;
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                        Err(error) if error.raw_os_error() == Some(libc::EIO) => break,
                        _ => {}
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) if error.raw_os_error() == Some(libc::EIO) => break,
            Err(error) => panic!("PTY read failed: {error}"),
        }
        if sent_input && row_text(&terminal, 3).starts_with("PTY_IN") {
            break;
        }
    }

    assert!(
        sent_input,
        "shell did not produce its initial marker in time"
    );
    assert!(row_text(&terminal, 0).starts_with("PTY_OUT"));
    assert!(row_text(&terminal, 2).starts_with("5 44"));
    assert!(row_text(&terminal, 3).starts_with("PTY_IN"));
    assert_eq!(
        terminal.active_grid().cell(3, 0).unwrap().fg,
        0x0100_0000 | 2
    );
    assert!(pty.wait().unwrap().success());
    assert!(pty.close().unwrap().success());
}

/// Ctrl+C is handled by the PTY line discipline: the foreground process
/// group receives SIGINT while the interactive shell survives, prints a new
/// prompt, and can run the next command. The shell is then exited through
/// EOF and reaped.
#[test]
fn ctrl_c_interrupts_the_foreground_job_but_not_the_shell() {
    let size = PtySize::new(80, 24).unwrap();
    let mut pty = Pty::spawn_command(
        Path::new("/bin/bash"),
        &["--norc", "--noprofile", "-i"],
        size,
    )
    .expect("the Linux PTY should spawn bash");
    let mut terminal = Terminal::new(size.columns as usize, size.rows as usize).unwrap();
    let shell_pid = pty.child_id();

    // Let the interactive prompt settle.
    thread::sleep(Duration::from_millis(200));
    drain(&mut pty, &mut terminal).unwrap();

    // A foreground `yes` floods the PTY until Ctrl+C reaches its process group.
    pty.write(b"yes\n").unwrap();
    wait_for_output(&mut pty, &mut terminal, Duration::from_secs(5), |read| {
        read > 64
    })
    .expect("yes should produce output");
    pty.write(b"\x03").unwrap();

    // After the interrupt the stream must fall quiet: if `yes` survived, the
    // drain below would keep returning data until the deadline.
    wait_for_quiet(&mut pty, &mut terminal, Duration::from_secs(10));
    assert!(
        !child_commands(shell_pid).iter().any(|name| name == "yes"),
        "the interrupted `yes` must be reaped, not left running"
    );
    assert!(
        pty.try_wait().unwrap().is_none(),
        "Ctrl+C must not terminate the interactive shell"
    );

    // The prompt is usable: the next command reaches the terminal state.
    pty.write(b"printf 'AFTER_CTRL_C\\n'\n").unwrap();
    wait_for_text(
        &mut pty,
        &mut terminal,
        Duration::from_secs(5),
        "AFTER_CTRL_C",
    )
    .expect("the shell should run a command after Ctrl+C");

    pty.write(b"exit\n").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        drain(&mut pty, &mut terminal).unwrap();
        match pty.try_wait().unwrap() {
            Some(status) => {
                assert!(status.success());
                assert!(pty.close().unwrap().success());
                return;
            }
            None => thread::sleep(Duration::from_millis(5)),
        }
    }
    panic!("the shell did not exit after `exit`");
}

/// Reads until the PTY would block, the child closes it, or the per-call
/// budget is reached (a flooding foreground job would otherwise never let
/// this return). Returns the number of bytes consumed.
fn drain(pty: &mut Pty, terminal: &mut Terminal) -> io::Result<usize> {
    const PER_CALL_BUDGET: usize = 1 << 16;
    let mut total = 0;
    let mut buffer = [0_u8; 4096];
    while total < PER_CALL_BUDGET {
        match pty.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => {
                total += length;
                let replies = terminal.process(&buffer[..length]);
                if !replies.is_empty() {
                    let _ = pty.write(&replies);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) if error.raw_os_error() == Some(libc::EIO) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

fn wait_for_output(
    pty: &mut Pty,
    terminal: &mut Terminal,
    timeout: Duration,
    predicate: impl Fn(usize) -> bool,
) -> Option<()> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate(drain(pty, terminal).unwrap()) {
            return Some(());
        }
        thread::sleep(Duration::from_millis(5));
    }
    None
}

/// Waits until no output arrives for a full quiet window.
fn wait_for_quiet(pty: &mut Pty, terminal: &mut Terminal, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut quiet_since = None;
    while Instant::now() < deadline {
        if drain(pty, terminal).unwrap() > 0 {
            quiet_since = None;
        } else {
            let since = *quiet_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(400) {
                return;
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("output never went quiet; the foreground job may still be running");
}

fn wait_for_text(
    pty: &mut Pty,
    terminal: &mut Terminal,
    timeout: Duration,
    needle: &str,
) -> Option<()> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        drain(pty, terminal).unwrap();
        let mut row = 0;
        while terminal.active_grid().row_at(row).is_some() {
            if row_text(terminal, row).contains(needle) {
                return Some(());
            }
            row += 1;
        }
        thread::sleep(Duration::from_millis(5));
    }
    None
}

/// Command names of the direct children of `pid`, read from procfs.
fn child_commands(pid: u32) -> Vec<String> {
    let children =
        std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
    children
        .split_whitespace()
        .filter_map(|child| {
            std::fs::read_to_string(format!("/proc/{child}/comm"))
                .ok()
                .map(|name| name.trim().to_string())
        })
        .collect()
}

fn row_text(terminal: &Terminal, row: usize) -> String {
    terminal
        .active_grid()
        .row_at(row)
        .unwrap()
        .cells()
        .iter()
        .map(|cell| {
            if cell.content == 0 {
                '.'
            } else {
                char::from_u32(cell.content).unwrap_or('?')
            }
        })
        .collect()
}
