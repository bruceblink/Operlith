//! Opt-in test: only a sandboxed helper may signal the parent's owned child.

use super::*;
use std::{
    os::unix::process::ExitStatusExt,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const TEST: &str =
    "process_control::macos::permission_tests::sandbox_denies_owned_signal_without_exit";
const ROLE: &str = "OPERLITH_TEST_SIGNAL_SANDBOX_HELPER";
const TARGET: &str = "OPERLITH_TEST_SIGNAL_OWNED_PID";
const START: &str = "OPERLITH_TEST_SIGNAL_OWNED_START";
const PARENT: &str = "OPERLITH_TEST_SIGNAL_OWNER_PID";

struct OwnedChild(Child);

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn number<T: std::str::FromStr>(name: &str) -> Result<T, Box<dyn std::error::Error>> {
    std::env::var(name)?
        .parse()
        .map_err(|_| format!("invalid test parameter {name}").into())
}

fn check_in_sandbox() -> Result<(), Box<dyn std::error::Error>> {
    let parent: u32 = number(PARENT)?;
    // SAFETY: getppid has no arguments or side effects.
    if unsafe { libc::getppid() } as u32 != parent || parent <= 1 {
        return Err("helper parent does not match test owner".into());
    }
    let identity = ProcessIdentity {
        pid: number(TARGET)?,
        start_time_ticks: number(START)?,
    };
    let info = read_identity(identity.pid).map_err(|error| error.to_string())?;
    if info.bsd.pbi_ppid != parent
        || process_name(identity.pid).map_err(|e| e.to_string())? != "sleep"
    {
        return Err("target is not the owner's sleep child".into());
    }
    let token = token_for(&identity, &info).map_err(|error| error.to_string())?;
    let signal = signal_function().map_err(|error| error.to_string())?;
    for (number, action) in [
        (libc::SIGTERM, ProcessSignal::Terminate),
        (libc::SIGKILL, ProcessSignal::Kill),
    ] {
        // SAFETY: token binds the verified direct child and its current PID version.
        assert_eq!(unsafe { signal(&token, number) }, libc::EPERM);
        assert_eq!(
            send(&identity, Some("sleep"), action),
            Err(ActionError::PermissionDenied)
        );
    }
    Ok(())
}

fn wait_for_helper(helper: &mut OwnedChild) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = helper.0.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err("sandbox helper failed".into())
            };
        }
        if Instant::now() >= deadline {
            return Err("sandbox helper timed out".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires macOS sandbox-exec; signals only a test-owned child"]
fn sandbox_denies_owned_signal_without_exit() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os(ROLE).is_some() {
        return check_in_sandbox();
    }
    let mut target = OwnedChild(Command::new("/bin/sleep").arg("60").spawn()?);
    let info = read_identity(target.0.id()).map_err(|error| error.to_string())?;
    if info.bsd.pbi_ppid != std::process::id() {
        return Err("target parent does not match test owner".into());
    }
    let ticks = info.bsd.pbi_start_tvsec * 1_000_000 + info.bsd.pbi_start_tvusec;
    let mut helper = OwnedChild(
        Command::new("/usr/bin/sandbox-exec")
            .args(["-p", "(version 1)(allow default)(deny signal)"])
            .arg(std::env::current_exe()?)
            .args(["--ignored", "--exact", TEST, "--test-threads=1"])
            .env(ROLE, "1")
            .env(TARGET, target.0.id().to_string())
            .env(START, ticks.to_string())
            .env(PARENT, std::process::id().to_string())
            .stdin(Stdio::null())
            .spawn()?,
    );
    wait_for_helper(&mut helper)?;
    assert!(target.0.try_wait()?.is_none(), "owned target exited");
    target.0.kill()?;
    assert_eq!(target.0.wait()?.signal(), Some(libc::SIGKILL));
    Ok(())
}
