//! 在隔离 Kafka 上生成超过一页的真实消费者组 Offset 快照。
//!
//! 使用 scripts/kafka-test/compose.yaml 的隔离副本启动 Kafka，并确认回环端口。
//! 将 OPERLITH_TEST_KAFKA_BOOTSTRAP 设为该端口，再为快照创建唯一临时目录。
//! 将 OPERLITH_KAFKA_SNAPSHOT_PATH 设为该目录中尚不存在的 snapshot.json。
//! 运行 cargo test --locked -p operlith-infra-kafka --features cmake-build
//! --test docker_kafka_pagination -- --ignored --nocapture --test-threads=1，
//! 随后运行 cargo test --locked -p operlith-tool-kafka
//! real_consumer_group_snapshot_pages_without_refetch -- --ignored。
//! 测试检查集群 ID，只写专用测试集群。完成后清理本次 Compose 和临时目录。
#![cfg(feature = "cmake-build")]

use operlith_domain::entities::KafkaClusterConfig;
use operlith_domain::traits::KafkaDriver;
use operlith_infra_kafka::RdkafkaDriver;
use rdkafka::ClientConfig;
use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::consumer::{BaseConsumer, CommitMode, Consumer};
use rdkafka::producer::{FutureProducer, FutureRecord};
use rdkafka::topic_partition_list::{Offset, TopicPartitionList};
use std::io::Write;
use std::net::SocketAddr;
use std::time::Duration;

#[test]
#[ignore = "requires isolated loopback Kafka and a snapshot output path"]
fn docker_kafka_reads_paginated_consumer_group_snapshot() -> Result<(), Box<dyn std::error::Error>>
{
    let bootstrap = std::env::var("OPERLITH_TEST_KAFKA_BOOTSTRAP")?;
    let address: SocketAddr = bootstrap.parse()?;
    assert!(address.ip().is_loopback(), "测试地址必须为回环地址");
    let snapshot = std::env::var("OPERLITH_KAFKA_SNAPSHOT_PATH")?;
    let config = KafkaClusterConfig::new("隔离分页测试", vec![bootstrap.clone()]);
    let driver = RdkafkaDriver::new();
    let metadata = smol::block_on(driver.cluster_metadata(&config))?;
    assert_eq!(
        metadata.cluster_id.as_deref(),
        Some("MkU3OEVBNTcwNTJENDM2Qk"),
        "只允许写入专用测试集群"
    );

    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let topic = format!("operlith.pagination.{suffix}");
    let group = format!("operlith.pagination.{suffix}");
    let mut client = ClientConfig::new();
    client.set("bootstrap.servers", &bootstrap);
    let admin: AdminClient<_> = client.create()?;
    let options = AdminOptions::new().operation_timeout(Some(Duration::from_secs(20)));
    let topics = [NewTopic::new(&topic, 51, TopicReplication::Fixed(1))];
    let created = smol::block_on(admin.create_topics(&topics, &options))?;
    assert!(created.iter().all(Result::is_ok), "{created:?}");

    let producer: FutureProducer = client.create()?;
    for partition in 0..51 {
        let record = FutureRecord::to(&topic)
            .partition(partition)
            .key("fixture")
            .payload("pagination");
        smol::block_on(producer.send(record, Duration::from_secs(10)))
            .map_err(|(error, _)| error)?;
    }
    client.set("group.id", &group);
    let consumer: BaseConsumer = client.create()?;
    let mut offsets = TopicPartitionList::new();
    for partition in 0..51 {
        offsets.add_partition_offset(&topic, partition, Offset::Offset(0))?;
    }
    consumer.commit(&offsets, CommitMode::Sync)?;
    let groups = smol::block_on(driver.list_consumer_groups(&config))?;
    let result = groups
        .iter()
        .find(|item| item.group_id == group)
        .ok_or("找不到测试组")?;
    assert_eq!(result.offsets.len(), 51);
    for (partition, offset) in result.offsets.iter().enumerate() {
        assert_eq!(offset.topic, topic);
        assert_eq!(offset.partition as usize, partition);
        assert_eq!(offset.committed_offset, Some(0));
        assert_eq!(offset.end_offset, Some(1));
        assert_eq!(offset.lag, Some(1));
    }
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(snapshot)?;
    output.write_all(&serde_json::to_vec(result)?)?;
    drop(consumer);
    drop(producer);
    let deleted = smol::block_on(admin.delete_topics(&[&topic], &options))?;
    assert!(deleted.iter().all(Result::is_ok), "{deleted:?}");
    Ok(())
}
