//! Linux 远程主机的相邻样本换算，不依赖传输或界面。
use std::time::Duration;

/// 采集方为每个工作区内的目标分配唯一来源号，在连接、启动期、
/// CPU 范围或网卡变化时切换代次。即使采样失败也消耗时隙序号。
#[derive(Clone, Copy, Debug)]
pub struct Counters {
    pub source: u64,
    pub generation: u64,
    pub sequence: u64,
    /// 同一启动期内的远端时间，不使用本机收到回复的时间。
    pub uptime: Duration,
    /// /proc/stat 的 user、nice、system、idle、iowait、irq、softirq、steal。
    pub cpu: Option<[u64; 8]>,
    /// 同一网卡累计接收、发送字节数。
    pub network: Option<[u64; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    FirstSample,
    SourceChanged,
    Discontinuous,
    Clock,
    Missing,
    Reset,
    NoTicks,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    pub execution_percent: Result<f64, Gap>,
    pub bytes_per_second: Result<[f64; 2], Gap>,
}

impl Rates {
    fn gap(reason: Gap) -> Self {
        Self {
            execution_percent: Err(reason),
            bytes_per_second: Err(reason),
        }
    }
}

impl Counters {
    /// 只换算已按归属筛选的相邻时隙。调用方仍须拒绝迟到结果，不能
    /// 用被拒绝的旧样本替换当前基线。字段回退仅中断相应指标。
    pub fn since(&self, previous: Option<&Self>) -> Rates {
        let Some(prev) = previous else {
            return Rates::gap(Gap::FirstSample);
        };
        if (self.source, self.generation) != (prev.source, prev.generation) {
            return Rates::gap(Gap::SourceChanged);
        }
        if prev.sequence.checked_add(1) != Some(self.sequence) {
            return Rates::gap(Gap::Discontinuous);
        }
        if self.uptime <= prev.uptime {
            return Rates::gap(Gap::Clock);
        }
        let seconds = (self.uptime - prev.uptime).as_secs_f64();
        Rates {
            execution_percent: delta(self.cpu, prev.cpu).and_then(execution),
            bytes_per_second: delta(self.network, prev.network)
                .map(|bytes| bytes.map(|value| value as f64 / seconds)),
        }
    }
}

fn delta<const N: usize>(now: Option<[u64; N]>, prior: Option<[u64; N]>) -> Result<[u64; N], Gap> {
    let (mut counters, previous) = now.zip(prior).ok_or(Gap::Missing)?;
    for (counter, old) in counters.iter_mut().zip(previous) {
        *counter = counter.checked_sub(old).ok_or(Gap::Reset)?;
    }
    Ok(counters)
}

fn execution(ticks: [u64; 8]) -> Result<f64, Gap> {
    let [user, nice, system, idle, wait, irq, softirq, steal] = ticks.map(u128::from);
    let busy = user + nice + system + irq + softirq;
    let total = busy + idle + wait + steal;
    if total == 0 {
        return Err(Gap::NoTicks);
    }
    Ok(busy as f64 * 100.0 / total as f64)
}

#[cfg(test)]
mod tests;
