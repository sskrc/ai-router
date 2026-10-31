//! How much video memory a device has and a process takes, as `nvidia-smi`
//! says (ai-router-2026-11-01.md section 3, rule 4).
//!
//! The arbiter loads as many models on a group as its memory allows, so it
//! needs the memory of the group's device and what each model takes. The
//! AI-Router asks here for the first, and the whisper service for what its
//! child takes. Everything answers `None` or an empty list when the tool is
//! not there, the driver does not answer, or the process is not in the
//! tool's view (another PID namespace): the arbiter then loads the models of
//! the group one at a time, as it did before it knew sizes.
//!
//! Nothing here creates a CUDA context; `nvidia-smi` reads the driver.

use std::time::Duration;

const MIB: u64 = 1024 * 1024;

/// How long `nvidia-smi` may take to answer.
const QUERY_TIMEOUT: Duration = Duration::from_secs(10);

/// One GPU and the memory it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuMemory {
    pub index: u32,
    pub total_bytes: u64,
}

/// The lines of `nvidia-smi --query-gpu=index,memory.total --format=csv,noheader,nounits`
/// (MiB). A line that is not `index, number` is left out.
pub fn parse_totals(output: &str) -> Vec<GpuMemory> {
    output
        .lines()
        .filter_map(|line| {
            let (index, total) = line.split_once(',')?;
            Some(GpuMemory { index: index.trim().parse().ok()?, total_bytes: total.trim().parse::<u64>().ok()?.checked_mul(MIB)? })
        })
        .collect()
}

/// The sum of the memory of `pids` in the lines of
/// `nvidia-smi --query-compute-apps=pid,used_memory --format=csv,noheader,nounits`
/// (MiB). `None` when none of the pids is listed (a process the tool does not
/// see, or that holds no memory, is not a size of zero).
pub fn parse_process_memory(output: &str, pids: &[u32]) -> Option<u64> {
    let mut found = false;
    let mut sum = 0u64;
    for line in output.lines() {
        let Some((pid, used)) = line.split_once(',') else {
            continue;
        };
        let (Ok(pid), Ok(used)) = (pid.trim().parse::<u32>(), used.trim().parse::<u64>()) else {
            continue;
        };
        if pids.contains(&pid) {
            found = true;
            sum = sum.saturating_add(used.saturating_mul(MIB));
        }
    }
    found.then_some(sum)
}

/// The pids in the lines of `nvidia-smi --query-compute-apps=pid,used_memory ...`.
pub fn parse_compute_pids(output: &str) -> Vec<u32> {
    let mut pids: Vec<u32> = output.lines().filter_map(|line| line.split_once(',')?.0.trim().parse().ok()).collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// The one pid that is in `after` and not in `before`: the process that began to
/// use a device between the two looks. `None` when none did, or more than one
/// (another process began too: which is ours is not known).
pub fn the_new_pid(before: &[u32], after: &[u32]) -> Option<u32> {
    let mut new = after.iter().copied().filter(|pid| !before.contains(pid));
    let first = new.next()?;
    new.next().is_none().then_some(first)
}

/// The numbers a process is known by, from the line `NSpid:` of its
/// `/proc/<pid>/status`: its own, and the one it has in each namespace above
/// (the driver names a process by the host's number).
pub fn parse_ns_pids(status: &str) -> Vec<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("NSpid:"))
        .map(|rest| rest.split_whitespace().filter_map(|pid| pid.parse().ok()).collect())
        .unwrap_or_default()
}

async fn nvidia_smi(arguments: &[&str]) -> Option<String> {
    let mut command = tokio::process::Command::new("nvidia-smi");
    command.args(arguments).kill_on_drop(true).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let output = tokio::time::timeout(QUERY_TIMEOUT, command.output()).await.ok()?.ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The NVIDIA GPUs of this machine and their memory; empty when there is no
/// `nvidia-smi` or it fails.
pub async fn totals() -> Vec<GpuMemory> {
    nvidia_smi(&["--query-gpu=index,memory.total", "--format=csv,noheader,nounits"]).await.map(|output| parse_totals(&output)).unwrap_or_default()
}

/// The pids that use a device now (as the driver names them: the host's, to a
/// process in another PID namespace); `None` when the tool cannot say.
pub async fn compute_pids() -> Option<Vec<u32>> {
    nvidia_smi(&["--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"]).await.map(|output| parse_compute_pids(&output))
}

/// What the process `pid` (and its other numbers in the namespaces above it)
/// takes of the devices; `None` when the tool cannot say.
pub async fn process_memory(pids: &[u32]) -> Option<u64> {
    let mut known: Vec<u32> = pids.to_vec();
    for pid in pids {
        if let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
            known.extend(parse_ns_pids(&status));
        }
    }
    let output = nvidia_smi(&["--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"]).await?;
    parse_process_memory(&output, &known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_totals_are_read_in_bytes() {
        let found = parse_totals("0, 12288\n1, 24576\nnot a line\n2, many\n");
        assert_eq!(found, [GpuMemory { index: 0, total_bytes: 12288 * MIB }, GpuMemory { index: 1, total_bytes: 24576 * MIB }]);
        assert!(parse_totals("").is_empty());
    }

    #[test]
    fn a_process_is_the_sum_of_its_lines() {
        let output = "100, 2048\n200, 512\n100, 1024\nnoise\n";
        assert_eq!(parse_process_memory(output, &[100]), Some(3072 * MIB), "two devices, one process");
        assert_eq!(parse_process_memory(output, &[100, 200]), Some(3584 * MIB));
        assert_eq!(parse_process_memory(output, &[300]), None, "not in the tool's view");
        assert_eq!(parse_process_memory("", &[100]), None);
    }

    #[test]
    fn the_process_that_began_to_use_a_device_is_the_one_new_pid() {
        assert_eq!(parse_compute_pids("20, 1\n10, 5\n20, 2\nnoise\n"), [10, 20]);
        assert_eq!(the_new_pid(&[10, 20], &[10, 20, 30]), Some(30));
        assert_eq!(the_new_pid(&[10, 20], &[10, 20]), None, "none began");
        assert_eq!(the_new_pid(&[10], &[10, 20, 30]), None, "two began: which is ours is not known");
        assert_eq!(the_new_pid(&[], &[]), None);
    }

    #[test]
    fn the_numbers_a_process_has_in_each_namespace_are_read() {
        assert_eq!(parse_ns_pids("Name:\tx\nNSpid:\t41234\t7\nUid:\t0\n"), [41234, 7]);
        assert_eq!(parse_ns_pids("Name:\tx\n"), Vec::<u32>::new());
    }

    /// Whatever the host has, asking does not fail: no tool is an empty answer.
    #[tokio::test]
    async fn asking_a_machine_without_the_tool_is_not_an_error() {
        let _ = totals().await;
        assert_eq!(process_memory(&[u32::MAX]).await, None);
    }
}
