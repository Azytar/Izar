use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Watches the files actually loaded, including imports, and the directories
/// that hold them. Failed edits are logged once and leave the active
/// configuration intact; explicit reload always retries.
///
/// A Linux inotify descriptor drives wakeups when available; `changed` also
/// compares metadata stamps, so a coalesced or missed event cannot lose an
/// edit. Without inotify the caller polls `changed` on a timer instead.
pub struct Watcher {
    pub path: Option<PathBuf>,
    sources: Vec<PathBuf>,
    stamps: Vec<Option<(SystemTime, u64)>>,
    inotify: Option<OwnedFd>,
    watched: Vec<PathBuf>,
}

impl Watcher {
    pub fn new(path: Option<PathBuf>) -> Self {
        let sources = path.as_ref().map_or_else(Vec::new, |path| {
            izar_config::AppConfig::load_with_sources(path)
                .map_or_else(|_| vec![path.clone()], |(_, sources)| sources)
        });
        let mut watcher = Self {
            path,
            sources,
            stamps: Vec::new(),
            inotify: inotify_create(),
            watched: Vec::new(),
        };
        watcher.watch_sources();
        watcher.stamps = watcher.snapshot();
        watcher
    }

    fn snapshot(&self) -> Vec<Option<(SystemTime, u64)>> {
        self.sources
            .iter()
            .map(|path| {
                std::fs::metadata(path)
                    .ok()
                    .and_then(|m| m.modified().ok().map(|time| (time, m.len())))
            })
            .collect()
    }

    /// The descriptor to register for readability, if inotify is available.
    pub fn fd(&self) -> Option<RawFd> {
        self.inotify.as_ref().map(AsRawFd::as_raw_fd)
    }

    /// Adds a directory whose edits should wake the event loop. Used for files
    /// outside the configuration tree, such as desktop cursor settings.
    pub fn watch_dir(&mut self, directory: &Path) {
        if self.watched.iter().any(|path| path == directory) {
            return;
        }
        let Some(inotify) = self.inotify.as_ref() else {
            return;
        };
        let Ok(path) = std::ffi::CString::new(directory.as_os_str().as_encoded_bytes()) else {
            return;
        };
        let mask = libc::IN_CLOSE_WRITE
            | libc::IN_MODIFY
            | libc::IN_MOVED_TO
            | libc::IN_CREATE
            | libc::IN_DELETE
            | libc::IN_ATTRIB;
        // SAFETY: inotify is an owned inotify descriptor and path is a valid
        // NUL-terminated string that outlives the call.
        let watch = unsafe { libc::inotify_add_watch(inotify.as_raw_fd(), path.as_ptr(), mask) };
        if watch != -1 {
            self.watched.push(directory.to_path_buf());
        }
    }

    fn watch_sources(&mut self) {
        let directories: Vec<PathBuf> = self
            .sources
            .iter()
            .filter_map(|source| source.parent().map(Path::to_path_buf))
            .collect();
        for directory in directories {
            self.watch_dir(&directory);
        }
    }

    fn drain_events(&mut self) {
        let Some(inotify) = self.inotify.as_ref() else {
            return;
        };
        let mut buffer = [0u8; 4096];
        loop {
            // SAFETY: buffer is writable for its full length and inotify stays
            // owned for the duration of the read.
            let count = unsafe {
                libc::read(
                    inotify.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                )
            };
            if count <= 0 {
                break;
            }
        }
    }

    pub fn changed(&mut self) -> bool {
        // Without inotify every call checks the stamps; with it, only a wakeup
        // or an explicit check does. Either way the stamps decide.
        self.drain_events();
        let next = self.snapshot();
        let changed = next != self.stamps;
        self.stamps = next;
        changed
    }

    pub fn loaded(&mut self, sources: Vec<PathBuf>) {
        self.sources = sources;
        self.watch_sources();
        self.stamps = self.snapshot();
    }
}

fn inotify_create() -> Option<OwnedFd> {
    // SAFETY: inotify_init1 takes flags only and returns a new descriptor or -1.
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    (fd != -1).then(|| {
        // SAFETY: inotify_init1 returned a new descriptor owned by this scope.
        unsafe { OwnedFd::from_raw_fd(fd) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_comparison_detects_edits_and_missing_files() {
        let directory = std::env::temp_dir().join(format!("izar-watch-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("config.toml");
        std::fs::write(&path, "[window]\nmax_fps = 60\n").unwrap();
        let mut watcher = Watcher::new(Some(path.clone()));
        assert!(!watcher.changed(), "an untouched file must not reload");
        // A different length keeps the check independent of timestamp granularity.
        std::fs::write(&path, "[window]\nmax_fps = 900\n").unwrap();
        assert!(watcher.changed(), "an edit must be detected");
        watcher.loaded(vec![path.clone()]);
        assert!(!watcher.changed(), "reloading resets the baseline");
        std::fs::remove_file(&path).unwrap();
        assert!(watcher.changed(), "removal is a change");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn watching_a_missing_directory_is_harmless() {
        let mut watcher = Watcher::new(None);
        watcher.watch_dir(Path::new("/nonexistent/izar/never"));
        assert!(!watcher.changed());
    }
}
