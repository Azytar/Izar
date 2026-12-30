use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

pub struct Termination {
    fd: OwnedFd,
    previous: libc::sigset_t,
}

impl Termination {
    pub fn new() -> io::Result<Self> {
        // SAFETY: both sets are writable stack storage. Block before creating
        // Vulkan threads so all threads route termination to this signalfd.
        let (fd, previous) = unsafe {
            let mut mask = std::mem::zeroed();
            let mut previous = std::mem::zeroed();
            libc::sigemptyset(&mut mask);
            // SIGCHLD is included so a child exiting while a descendant
            // keeps the PTY slave open still wakes the event loop; the
            // reader distinguishes it from real termination requests.
            for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGCHLD] {
                libc::sigaddset(&mut mask, signal);
            }
            let error = libc::pthread_sigmask(libc::SIG_BLOCK, &mask, &mut previous);
            if error != 0 {
                return Err(io::Error::from_raw_os_error(error));
            }
            let fd = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
            if fd == -1 {
                let error = io::Error::last_os_error();
                libc::pthread_sigmask(libc::SIG_SETMASK, &previous, std::ptr::null_mut());
                return Err(error);
            }
            (OwnedFd::from_raw_fd(fd), previous)
        };
        Ok(Self { fd, previous })
    }

    pub fn fd(&self) -> i32 {
        self.fd.as_raw_fd()
    }

    /// Drains pending signals. Returns true when a termination signal
    /// (INT, TERM or HUP) was among them; SIGCHLD alone returns false
    /// and simply wakes the caller to re-check child state.
    pub fn drain_has_termination(&self) -> bool {
        let mut termination = false;
        loop {
            // SAFETY: `info` is writable storage for one siginfo record
            // and the fd is this signalfd, nonblocking by construction.
            let (read, signo) = unsafe {
                let mut info: libc::signalfd_siginfo = std::mem::zeroed();
                let read = libc::read(
                    self.fd(),
                    (&mut info as *mut libc::signalfd_siginfo).cast(),
                    size_of::<libc::signalfd_siginfo>(),
                );
                (read, info.ssi_signo)
            };
            if read != size_of::<libc::signalfd_siginfo>() as isize {
                return termination;
            }
            if signo == libc::SIGINT as u32
                || signo == libc::SIGTERM as u32
                || signo == libc::SIGHUP as u32
            {
                termination = true;
            }
        }
    }
}

impl Drop for Termination {
    fn drop(&mut self) {
        // SAFETY: previous is the calling thread's saved mask. Consume pending
        // termination before unblocking it, after the PTY child has been reaped.
        unsafe {
            let mut info: libc::signalfd_siginfo = std::mem::zeroed();
            while libc::read(
                self.fd(),
                (&mut info as *mut libc::signalfd_siginfo).cast(),
                size_of::<libc::signalfd_siginfo>(),
            ) > 0
            {}
            libc::pthread_sigmask(libc::SIG_SETMASK, &self.previous, std::ptr::null_mut());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn the_shell_does_not_inherit_the_event_loops_blocked_signals() {
        let _termination = Termination::new().unwrap();
        let mut pty = izar_pty::Pty::spawn_command(
            std::path::Path::new("/bin/sh"),
            &["-c", "kill -INT $$; exit 99"],
            izar_pty::PtySize::new(10, 2).unwrap(),
        )
        .unwrap();
        assert_eq!(pty.wait().unwrap().signal(), Some(libc::SIGINT));
    }

    #[test]
    fn sigchld_wakes_without_reporting_termination() {
        let termination = Termination::new().unwrap();
        // Both signals are blocked on this thread and queue to the
        // signalfd instead of taking their default actions.
        // SAFETY: raise() only sends the named signal to this thread.
        unsafe {
            assert_eq!(libc::raise(libc::SIGCHLD), 0);
        }
        assert!(!termination.drain_has_termination());
        // SAFETY: raise() only sends the named signal to this thread.
        unsafe {
            assert_eq!(libc::raise(libc::SIGTERM), 0);
        }
        assert!(termination.drain_has_termination());
        assert!(!termination.drain_has_termination());
    }
}
