//! 持续读取先核对真实 Broker 响应，再向界面报告连接成功。

use super::*;
use operlith_domain::entities::KafkaMessageTailStart;
use rdkafka::error::{KafkaError as RdkafkaError, RDKafkaErrorCode};

impl RdkafkaTransport {
    pub(super) fn create_tail_consumer(
        &self,
        config: &KafkaClusterConfig,
        request: &KafkaMessageTailRequest,
        next_offsets: &mut HashMap<i32, i64>,
        cancelled: &AtomicBool,
    ) -> Result<BaseConsumer> {
        if cancelled.load(Ordering::Acquire) {
            return Err(message_read_cancelled());
        }
        let consumer = self.create_consumer(config)?;
        let mut assignment = TopicPartitionList::new();
        let mut confirmed = false;
        for &partition in &request.partitions {
            let offset = if let Some(offset) = next_offsets.get(&partition).copied() {
                offset
            } else {
                let offset = match request.start {
                    KafkaMessageTailStart::Offset(offset) => offset,
                    KafkaMessageTailStart::Earliest | KafkaMessageTailStart::Latest => {
                        let (low, high) = wait_for_broker(
                            cancelled,
                            self.request_timeout,
                            "读取 Kafka 实时消息起始位置",
                            |timeout| consumer.fetch_watermarks(&request.topic, partition, timeout),
                        )?;
                        confirmed = true;
                        if request.start == KafkaMessageTailStart::Earliest {
                            low.max(0)
                        } else {
                            high.max(low).max(0)
                        }
                    }
                };
                next_offsets.insert(partition, offset);
                offset
            };
            assignment
                .add_partition_offset(&request.topic, partition, Offset::Offset(offset))
                .map_err(|error| errors::map_kafka_error(error, "分配 Kafka 实时消息 Partition"))?;
        }
        if !confirmed {
            let metadata = wait_for_broker(
                cancelled,
                self.request_timeout,
                "确认 Kafka 实时消息分区",
                |timeout| {
                    consumer
                        .client()
                        .fetch_metadata(Some(&request.topic), timeout)
                },
            )?;
            confirm_partitions(&metadata, request)?;
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(message_read_cancelled());
        }
        consumer
            .assign(&assignment)
            .map_err(|error| errors::map_kafka_error(error, "分配 Kafka 实时消息 Partition"))?;
        Ok(consumer)
    }
}

/// 保留每次协议请求的配置时限。同步请求返回后检查取消，避免发送迟到的连接事件。
fn wait_for_broker<T>(
    cancelled: &AtomicBool,
    timeout: StdDuration,
    operation: &'static str,
    request: impl FnOnce(StdDuration) -> rdkafka::error::KafkaResult<T>,
) -> Result<T> {
    if cancelled.load(Ordering::Acquire) {
        return Err(message_read_cancelled());
    }
    let result = request(timeout);
    if cancelled.load(Ordering::Acquire) {
        return Err(message_read_cancelled());
    }
    result.map_err(|error| errors::map_kafka_error(error, operation))
}

/// 指定 Offset 和恢复位置时，本地 assign 不会等待 Broker。
fn confirm_partitions(
    metadata: &rdkafka::metadata::Metadata,
    request: &KafkaMessageTailRequest,
) -> Result<()> {
    let topic = metadata
        .topics()
        .iter()
        .find(|topic| topic.name() == request.topic)
        .ok_or_else(|| metadata_error(RDKafkaErrorCode::UnknownTopicOrPartition))?;
    if let Some(error) = topic.error() {
        return Err(metadata_error(error.into()));
    }
    for &id in &request.partitions {
        let partition = topic
            .partitions()
            .iter()
            .find(|partition| partition.id() == id)
            .ok_or_else(|| metadata_error(RDKafkaErrorCode::UnknownPartition))?;
        if let Some(error) = partition.error() {
            return Err(metadata_error(error.into()));
        }
        if partition.leader() < 0 {
            return Err(metadata_error(RDKafkaErrorCode::LeaderNotAvailable));
        }
    }
    Ok(())
}

fn metadata_error(code: RDKafkaErrorCode) -> DomainError {
    errors::map_kafka_error(RdkafkaError::MetadataFetch(code), "确认 Kafka 实时消息分区")
}
