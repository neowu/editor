//! TTY related functionality.

use std::env;
use std::ffi::CStr;
use std::ffi::CString;
use std::fs::File;
use std::io::Error as IoError;
use std::io::ErrorKind;
use std::io::Read as _;
use std::mem::MaybeUninit;
use std::os::fd::FromRawFd as _;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::io::AsRawFd as _;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Child;
use std::process::Command;
use std::ptr;
use std::sync::Arc;

use async_macos::command::spawn_lock;
use libc::F_GETFL;
use libc::F_SETFL;
use libc::O_NONBLOCK;
use libc::TIOCSCTTY;
use libc::c_int;
use libc::fcntl;
use log::error;
use polling::Event;
use polling::PollMode;
use polling::Poller;
use signal_hook::SigId;
use signal_hook::consts as sigconsts;
use signal_hook::low_level::pipe as signal_pipe;
use signal_hook::low_level::unregister as unregister_signal;

use crate::event::OnResize;
use crate::event::WindowSize;
use crate::tty::ChildEvent;
use crate::tty::EventedPty;
use crate::tty::EventedReadWrite;
use crate::tty::Options;

// Interest in PTY read/writes.
pub(crate) const PTY_READ_WRITE_TOKEN: usize = 0;

// Interest in new child events.
pub(crate) const PTY_CHILD_EVENT_TOKEN: usize = 1;

macro_rules! die {
    ($($arg:tt)*) => {{
        error!($($arg)*);
        std::process::exit(1);
    }};
}

/// Really only needed on BSD, but should be fine elsewhere.
fn set_controlling_terminal(fd: c_int) -> Result<(), IoError> {
    let res = unsafe {
        // TIOSCTTY changes based on platform and the `ioctl` call is different based on architecture (32/64). So a
        // generic cast is used to make sure there are no issues.
        #[allow(clippy::cast_lossless)]
        libc::ioctl(fd, TIOCSCTTY as u64, 0)
    };

    if res == 0 { Ok(()) } else { Err(IoError::last_os_error()) }
}

#[derive(Debug)]
struct Passwd<'a> {
    name: &'a str,
    dir: &'a str,
    shell: &'a str,
}

/// Return a Passwd struct with pointers into the provided buf.
fn get_pw_entry(buf: &mut [i8; 1024]) -> Result<Passwd<'_>, IoError> {
    // Create zeroed passwd struct.
    let mut entry: MaybeUninit<libc::passwd> = MaybeUninit::uninit();

    let mut res: *mut libc::passwd = ptr::null_mut();

    // Try and read the pw file.
    let uid = unsafe { libc::getuid() };
    let status =
        unsafe { libc::getpwuid_r(uid, entry.as_mut_ptr(), buf.as_mut_ptr().cast::<i8>(), buf.len(), &raw mut res) };
    let entry = unsafe { entry.assume_init() };

    if status < 0 {
        return Err(IoError::other("getpwuid_r failed"));
    }

    if res.is_null() {
        return Err(IoError::other("pw not found"));
    }

    // Sanity check.
    assert_eq!(entry.pw_uid, uid);

    // Build a borrowed Passwd struct.
    Ok(Passwd {
        name: unsafe { CStr::from_ptr(entry.pw_name).to_str().expect("the user name is UTF-8") },
        dir: unsafe { CStr::from_ptr(entry.pw_dir).to_str().expect("the home directory is UTF-8") },
        shell: unsafe { CStr::from_ptr(entry.pw_shell).to_str().expect("the shell path is UTF-8") },
    })
}

pub struct Pty {
    child: Child,
    file: File,
    signals: UnixStream,
    sig_id: SigId,
}

impl Pty {
    pub const fn child(&self) -> &Child {
        &self.child
    }

    pub const fn file(&self) -> &File {
        &self.file
    }
}

/// User information that is required for a new shell session.
struct ShellUser {
    user: String,
    home: String,
    shell: String,
}

impl ShellUser {
    /// look for shell, username, longname, and home dir in the respective environment variables
    /// before falling back on looking into `passwd`.
    fn from_env() -> Result<Self, IoError> {
        let mut buf = [0; 1024];
        let pw = get_pw_entry(&mut buf);

        match (env::var("USER").ok(), env::var("HOME").ok(), env::var("SHELL").ok()) {
            (Some(user), Some(home), Some(shell)) => Ok(Self { user, home, shell }),
            (user, home, shell) => {
                let pw = pw?;
                Ok(Self {
                    user: user.unwrap_or_else(|| pw.name.to_owned()),
                    home: home.unwrap_or_else(|| pw.dir.to_owned()),
                    shell: shell.unwrap_or_else(|| pw.shell.to_owned()),
                })
            }
        }
    }
}

fn default_shell_command(shell: &str, user: &str, home: &str) -> Command {
    let shell_name = shell.rsplit('/').next().unwrap_or(shell);

    // On macOS, use the `login` command so the shell will appear as a tty session.
    let mut login_command = Command::new("/usr/bin/login");

    // Exec the shell with argv[0] prepended by '-' so it becomes a login shell.
    // `login` normally does this itself, but `-l` disables this.
    let exec = format!("exec -a -{shell_name} {shell}");

    // Since we use -l, `login` will not change directory to the user's home. However, `login` only checks the current
    // working directory for a .hushlogin file, causing it to miss any in the user's home directory.
    let has_home_hushlogin = Path::new(home).join(".hushlogin").exists();

    // -f: Bypasses authentication for the already-logged-in user. -l: Skips changing directory to $HOME and prepending
    // '-' to argv[0]. -p: Preserves the environment. -q: Act as if `.hushlogin` exists.
    let flags = if has_home_hushlogin { "-qflp" } else { "-flp" };
    login_command.args([flags, user, "/bin/zsh", "-fc", &exec]);
    login_command
}

/// A thread's signal mask, captured on one thread to be given to PTY children spawned on another.
#[derive(Clone, Copy)]
pub struct SignalMask(libc::sigset_t);

impl SignalMask {
    /// The calling thread's signal mask.
    pub fn current() -> Result<Self, IoError> {
        Self::swap(ptr::null())
    }

    /// Sets the calling thread's signal mask, returning the previous one.
    fn set(&self) -> Result<Self, IoError> {
        Self::swap(&raw const self.0)
    }

    fn swap(new: *const libc::sigset_t) -> Result<Self, IoError> {
        let mut previous = MaybeUninit::<libc::sigset_t>::uninit();
        // `pthread_sigmask` may only write part of `sigset_t`; start from an empty set.
        if unsafe { libc::sigemptyset(previous.as_mut_ptr()) } != 0 {
            return Err(IoError::last_os_error());
        }
        let result = unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, new, previous.as_mut_ptr()) };
        if result != 0 {
            return Err(IoError::from_raw_os_error(result));
        }
        Ok(Self(unsafe { previous.assume_init() }))
    }
}

/// Open a PTY pair `(master, slave)` of the given size, both close-on-exec.
fn openpty(mut winsize: libc::winsize) -> Result<(OwnedFd, OwnedFd), IoError> {
    let mut master: c_int = -1;
    let mut slave: c_int = -1;
    let res =
        unsafe { libc::openpty(&raw mut master, &raw mut slave, ptr::null_mut(), ptr::null_mut(), &raw mut winsize) };
    if res != 0 {
        return Err(IoError::last_os_error());
    }
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };

    // `openpty` cannot set CLOEXEC itself; `new` holds the spawn lock so no child inherits the fds in between.
    for fd in [&master, &slave] {
        let flags = unsafe { fcntl(fd.as_raw_fd(), libc::F_GETFD) };
        if flags == -1 || unsafe { fcntl(fd.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) } == -1 {
            return Err(IoError::last_os_error());
        }
    }
    Ok((master, slave))
}

/// Create a new TTY. The child inherits the spawning thread's signal mask, so
/// `child_signal_mask` is swapped in on this thread for the spawn.
pub fn new(
    config: &Options,
    window_size: WindowSize,
    window_id: u64,
    child_signal_mask: Option<SignalMask>,
) -> Result<Pty, IoError> {
    let _guard = spawn_lock();
    let (master, slave) = openpty(window_size.to_winsize())?;
    let previous_mask = child_signal_mask.as_ref().map(SignalMask::set).transpose()?;
    let pty = from_fd(config, window_id, master, slave);
    if let Some(previous_mask) = previous_mask {
        previous_mask.set()?;
    }
    pty
}

/// Create a new TTY from a PTY's file descriptors.
fn from_fd(config: &Options, window_id: u64, master: OwnedFd, slave: OwnedFd) -> Result<Pty, IoError> {
    let master_fd = master.as_raw_fd();
    let slave_fd = slave.as_raw_fd();

    let mut termios = MaybeUninit::<libc::termios>::uninit();
    if unsafe { libc::tcgetattr(master_fd, termios.as_mut_ptr()) } == 0 {
        // Set character encoding to UTF-8.
        let mut termios = unsafe { termios.assume_init() };
        termios.c_iflag |= libc::IUTF8;
        unsafe {
            libc::tcsetattr(master_fd, libc::TCSANOW, &raw const termios);
        }
    }

    let user = ShellUser::from_env()?;

    let mut builder = if let Some(shell) = config.shell.as_ref() {
        let mut cmd = Command::new(&shell.program);
        cmd.args(shell.args.as_slice());
        cmd
    } else {
        default_shell_command(&user.shell, &user.user, &user.home)
    };

    // Setup child stdin/stdout/stderr as slave fd of PTY.
    builder.stdin(slave.try_clone()?);
    builder.stderr(slave.try_clone()?);
    builder.stdout(slave);

    // Setup shell environment.
    let window_id = window_id.to_string();
    builder.env("ALACRITTY_WINDOW_ID", &window_id);
    builder.env("USER", user.user);
    builder.env("HOME", user.home);
    // Set Window ID for clients relying on X11 hacks.
    builder.env("WINDOWID", window_id);
    for (key, value) in &config.env {
        builder.env(key, value);
    }

    // Prevent child processes from inheriting linux-specific startup notification env.
    builder.env_remove("XDG_ACTIVATION_TOKEN");
    builder.env_remove("DESKTOP_STARTUP_ID");

    let working_directory =
        config.working_directory.as_ref().and_then(|path| CString::new(path.as_os_str().as_bytes()).ok());

    unsafe {
        builder.pre_exec(move || {
            // Create a new process group.
            let err = libc::setsid();
            if err == -1 {
                return Err(IoError::last_os_error());
            }

            // Set working directory, ignoring invalid paths.
            if let Some(working_directory) = working_directory.as_ref() {
                libc::chdir(working_directory.as_ptr());
            }

            set_controlling_terminal(slave_fd)?;

            // No longer need slave/master fds.
            libc::close(slave_fd);
            libc::close(master_fd);

            libc::signal(libc::SIGCHLD, libc::SIG_DFL);
            libc::signal(libc::SIGHUP, libc::SIG_DFL);
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGQUIT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            libc::signal(libc::SIGALRM, libc::SIG_DFL);

            Ok(())
        });
    }

    // Prepare signal handling before spawning child.
    let (signals, sig_id) = {
        let (sender, recv) = UnixStream::pair()?;

        // Register the recv end of the pipe for SIGCHLD.
        let sig_id = signal_pipe::register(sigconsts::SIGCHLD, sender)?;
        recv.set_nonblocking(true)?;
        (recv, sig_id)
    };

    match builder.spawn() {
        Ok(child) => {
            unsafe {
                // Maybe this should be done outside of this function so nonblocking
                // isn't forced upon consumers. Although maybe it should be?
                set_nonblocking(master_fd)?;
            }

            Ok(Pty { child, file: File::from(master), signals, sig_id })
        }
        Err(err) => Err(IoError::new(
            err.kind(),
            format!("Failed to spawn command '{}': {}", builder.get_program().to_string_lossy(), err),
        )),
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Make sure the PTY is terminated properly.
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGHUP);
        }

        // Clear signal-hook handler.
        unregister_signal(self.sig_id);

        let _ = self.child.wait();
    }
}

impl EventedReadWrite for Pty {
    type Reader = File;
    type Writer = File;

    #[inline]
    unsafe fn register(&mut self, poll: &Arc<Poller>, mut interest: Event, poll_opts: PollMode) -> Result<(), IoError> {
        interest.key = PTY_READ_WRITE_TOKEN;
        unsafe {
            poll.add_with_mode(&self.file, interest, poll_opts)?;
        }

        unsafe { poll.add_with_mode(&self.signals, Event::readable(PTY_CHILD_EVENT_TOKEN), PollMode::Level) }
    }

    #[inline]
    fn reregister(&mut self, poll: &Arc<Poller>, mut interest: Event, poll_opts: PollMode) -> Result<(), IoError> {
        interest.key = PTY_READ_WRITE_TOKEN;
        poll.modify_with_mode(&self.file, interest, poll_opts)?;

        poll.modify_with_mode(&self.signals, Event::readable(PTY_CHILD_EVENT_TOKEN), PollMode::Level)
    }

    #[inline]
    fn deregister(&mut self, poll: &Arc<Poller>) -> Result<(), IoError> {
        poll.delete(&self.file)?;
        poll.delete(&self.signals)
    }

    #[inline]
    fn reader(&mut self) -> &mut File {
        &mut self.file
    }

    #[inline]
    fn writer(&mut self) -> &mut File {
        &mut self.file
    }
}

impl EventedPty for Pty {
    #[inline]
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        // See if there has been a SIGCHLD.
        let mut buf = [0_u8; 1];
        if let Err(err) = self.signals.read(&mut buf) {
            if err.kind() != ErrorKind::WouldBlock {
                error!("Error reading from signal pipe: {err}");
            }
            return None;
        }

        // Match on the child process.
        match self.child.try_wait() {
            Err(err) => {
                error!("Error checking child process termination: {err}");
                None
            }
            Ok(None) => None,
            Ok(exit_status) => Some(ChildEvent::Exited(exit_status)),
        }
    }
}

impl OnResize for Pty {
    /// Resize the PTY.
    fn on_resize(&mut self, window_size: WindowSize) {
        let win = window_size.to_winsize();

        let res = unsafe { libc::ioctl(self.file.as_raw_fd(), libc::TIOCSWINSZ, &raw const win) };

        if res < 0 {
            die!("ioctl TIOCSWINSZ failed: {}", IoError::last_os_error());
        }
    }
}

/// Types that can produce a `winsize`.
trait ToWinsize {
    /// Get a `winsize`.
    fn to_winsize(self) -> libc::winsize;
}

impl ToWinsize for WindowSize {
    fn to_winsize(self) -> libc::winsize {
        let ws_row = self.num_lines as libc::c_ushort;
        let ws_col = self.num_cols as libc::c_ushort;

        let ws_xpixel = ws_col * self.cell_width as libc::c_ushort;
        let ws_ypixel = ws_row * self.cell_height as libc::c_ushort;
        libc::winsize { ws_row, ws_col, ws_xpixel, ws_ypixel }
    }
}

unsafe fn set_nonblocking(fd: c_int) -> Result<(), IoError> {
    let res = unsafe { fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK) };
    if res == 0 { Ok(()) } else { Err(IoError::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_mask_set_returns_the_previous_mask() {
        let is_blocked = |mask: &SignalMask| unsafe { libc::sigismember(&raw const mask.0, libc::SIGUSR2) } == 1;

        let original = SignalMask::current().unwrap();
        assert!(!is_blocked(&original));

        let mut blocking = original;
        unsafe {
            libc::sigaddset(&raw mut blocking.0, libc::SIGUSR2);
        }
        assert!(!is_blocked(&blocking.set().unwrap()));
        assert!(is_blocked(&SignalMask::current().unwrap()));

        assert!(is_blocked(&original.set().unwrap()));
        assert!(!is_blocked(&SignalMask::current().unwrap()));
    }

    #[test]
    fn openpty_returns_a_sized_close_on_exec_pair() {
        let window_size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
        let (master, slave) = openpty(window_size.to_winsize()).unwrap();

        for fd in [&master, &slave] {
            let flags = unsafe { fcntl(fd.as_raw_fd(), libc::F_GETFD) };
            assert_eq!(flags & libc::FD_CLOEXEC, libc::FD_CLOEXEC);
        }
        assert_eq!(unsafe { libc::isatty(slave.as_raw_fd()) }, 1);

        let mut winsize = MaybeUninit::<libc::winsize>::uninit();
        assert_eq!(unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCGWINSZ, winsize.as_mut_ptr()) }, 0);
        let winsize = unsafe { winsize.assume_init() };
        assert_eq!((winsize.ws_row, winsize.ws_col, winsize.ws_xpixel, winsize.ws_ypixel), (24, 80, 640, 384));
    }

    #[test]
    fn new_restores_the_spawning_threads_signal_mask() {
        let options = Options {
            shell: Some(crate::tty::Shell::new("/bin/sh".to_owned(), vec!["-c".to_owned(), "exit 0".to_owned()])),
            ..Options::default()
        };
        let window_size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
        let before = SignalMask::current().unwrap();
        let mut child_mask = before;
        unsafe {
            libc::sigaddset(&raw mut child_mask.0, libc::SIGUSR2);
        }

        let _pty = new(&options, window_size, 0, Some(child_mask)).unwrap();
        let after = SignalMask::current().unwrap();
        assert_eq!(unsafe { libc::sigismember(&raw const after.0, libc::SIGUSR2) }, 0);
    }

    #[test]
    fn get_pw_entry_works() {
        let mut buf: [i8; 1024] = [0; 1024];
        let _pw = get_pw_entry(&mut buf).unwrap();
    }
}
