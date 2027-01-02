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

/// 同一会话内，以本机单调时钟的共同起点记录采集时间下界。
/// 只允许使用能确证的请求起点或时隙下界；不能用收到积压回复的时间替代。
#[derive(Clone, Copy, Debug)]
pub struct TimedCounters {
    pub counters: Counters,
    pub started: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    InvalidPeriod,
    Clock,
    Expired,
}

impl TimedCounters {
    /// 验证单点年龄。绘制时只需复核已计算结果的结束样本。
    pub fn check_age(&self, now: Duration, period: Duration) -> Result<(), Freshness> {
        let limit = period
            .checked_mul(2)
            .filter(|duration| !duration.is_zero())
            .ok_or(Freshness::InvalidPeriod)?;
        let age = now.checked_sub(self.started).ok_or(Freshness::Clock)?;
        if age >= limit {
            return Err(Freshness::Expired);
        }
        Ok(())
    }

    /// 仅在新帧到达时计算。积压后仅有一个有效点时，用它重建基线，
    /// 不发布跨越过期区间的差值。远端经过时间仍用于计算实际速率。
    pub fn live_rates(
        &self,
        previous: Option<&Self>,
        now: Duration,
        period: Duration,
    ) -> Result<Rates, Freshness> {
        self.check_age(now, period)?;
        if let Some(prior) = previous {
            prior.check_age(now, period)?;
            if prior.started >= self.started {
                return Err(Freshness::Clock);
            }
        }
        Ok(self.counters.since(previous.map(|sample| &sample.counters)))
    }
}

/// 每次切换目标或重连时由调用方创建新实例，代次不得复用。
/// 关闭时丢弃实例，收到回复不能自行切换来源。
pub struct MetricStream {
    source: u64,
    generation: u64,
    previous: Option<TimedCounters>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectedSample {
    WrongOwner,
    OutOfOrder,
    InvalidTime(Freshness),
}

impl MetricStream {
    pub fn new(source: u64, generation: u64) -> Self {
        Self {
            source,
            generation,
            previous: None,
        }
    }

    /// 拒绝的样本不改变基线。旧基线过期时只保留新起点，不跨空档计算。
    pub fn accept(
        &mut self,
        sample: TimedCounters,
        now: Duration,
        period: Duration,
    ) -> Result<Rates, RejectedSample> {
        let c = sample.counters;
        if (c.source, c.generation) != (self.source, self.generation) {
            return Err(RejectedSample::WrongOwner);
        }
        sample
            .check_age(now, period)
            .map_err(RejectedSample::InvalidTime)?;
        if self.previous.is_some_and(|prev| {
            c.sequence <= prev.counters.sequence
                || sample.started <= prev.started
                || c.uptime <= prev.counters.uptime
        }) {
            return Err(RejectedSample::OutOfOrder);
        }
        let rates = match sample.live_rates(self.previous.as_ref(), now, period) {
            Ok(rates) => rates,
            Err(Freshness::Expired) => Rates::gap(Gap::FirstSample),
            Err(error) => return Err(RejectedSample::InvalidTime(error)),
        };
        self.previous = Some(sample);
        Ok(rates)
    }
}

#[cfg(test)]
mod tests;
