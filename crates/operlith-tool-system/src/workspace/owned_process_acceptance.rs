//! Debug 隔离实窗仅允许操作本视图创建的固定测试进程。
use operlith_infra_system::{ProcessIdentity, ProcessRow};
#[cfg(all(debug_assertions, target_os = "macos"))]
use std::process::{Command, Stdio};
use std::{collections::BTreeMap, process::Child};

fn owns_identity(
    identities: &mut BTreeMap<u32, ProcessIdentity>,
    pids: &[u32],
    identity: &ProcessIdentity,
) -> bool {
    if identity.start_time_ticks == 0 || !pids.contains(&identity.pid) {
        return false;
    }
    identities
        .entry(identity.pid)
        .or_insert_with(|| identity.clone())
        == identity
}

/// 持有未回收的子进程句柄，避免退出后的 PID 被系统复用。
pub(crate) struct OwnedProcessAcceptance {
    children: Vec<Child>,
    identities: BTreeMap<u32, ProcessIdentity>,
}

impl OwnedProcessAcceptance {
    /// 仅在已核验隔离目录的 macOS Debug 启动路径调用。
    #[cfg(all(debug_assertions, target_os = "macos"))]
    pub(crate) fn start() -> Result<Self, String> {
        let mut owned = Self {
            children: Vec::new(),
            identities: BTreeMap::new(),
        };
        for _ in 0..2 {
            let child = Command::new("/bin/sleep")
                .arg("300")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|error| format!("无法启动隔离测试进程：{error}"))?;
            owned.children.push(child);
        }
        Ok(owned)
    }

    /// 保留仍由本视图持有且启动身份一致的进程行。
    pub(crate) fn filter(&mut self, processes: &mut Vec<ProcessRow>) {
        let pids = self.children.iter().map(Child::id).collect::<Vec<_>>();
        processes.retain(|row| owns_identity(&mut self.identities, &pids, &row.identity));
    }
}

impl Drop for OwnedProcessAcceptance {
    fn drop(&mut self) {
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(debug_assertions, target_os = "macos"))]
    #[test]
    fn dropping_acceptance_reaps_both_owned_children() -> Result<(), Box<dyn std::error::Error>> {
        let owned = OwnedProcessAcceptance::start()?;
        let pids = owned.children.iter().map(Child::id).collect::<Vec<_>>();
        assert_eq!(pids.len(), 2);
        assert_ne!(pids[0], pids[1]);
        drop(owned);
        for pid in pids {
            let status = Command::new("/bin/ps")
                .args(["-p", &pid.to_string(), "-o", "pid="])
                .stdout(Stdio::null())
                .status()?;
            assert!(!status.success(), "owned child was not reaped");
        }
        Ok(())
    }

    #[test]
    fn accepts_only_held_children_with_unchanged_start_identity() {
        let mut identities = std::collections::BTreeMap::new();
        let first = ProcessIdentity {
            pid: 42,
            start_time_ticks: 100,
        };
        let reused = ProcessIdentity {
            pid: 42,
            start_time_ticks: 200,
        };
        let unowned = ProcessIdentity {
            pid: 43,
            start_time_ticks: 100,
        };
        let unverified = ProcessIdentity {
            pid: 42,
            start_time_ticks: 0,
        };
        assert!(!owns_identity(&mut identities, &[42], &unverified));
        assert!(!owns_identity(&mut identities, &[42], &unowned));
        assert!(owns_identity(&mut identities, &[42], &first));
        assert!(!owns_identity(&mut identities, &[42], &reused));
        assert!(owns_identity(&mut identities, &[42], &first));
    }
}
