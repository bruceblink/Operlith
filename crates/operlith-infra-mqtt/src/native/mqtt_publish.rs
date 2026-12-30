    fn mqtt_publish_rejected(
        category: MqttErrorCategory,
        reason: impl std::fmt::Debug,
    ) -> DomainError {
        DomainError::Mqtt(MqttError::new(
            category,
            "发布 MQTT 5 消息",
            format!("Broker 拒绝 MQTT 5 发布：{reason:?}"),
        ))
    }

    fn check_publish_ack(reason: rumqttc::v5::mqttbytes::v5::PubAckReason) -> Result<()> {
        use rumqttc::v5::mqttbytes::v5::PubAckReason;
        match reason {
            PubAckReason::Success | PubAckReason::NoMatchingSubscribers => Ok(()),
            PubAckReason::NotAuthorized => Err(mqtt_publish_rejected(MqttErrorCategory::PermissionDenied, reason)),
            _ => Err(mqtt_publish_rejected(MqttErrorCategory::Protocol, reason)),
        }
    }

    fn check_publish_rec(reason: rumqttc::v5::mqttbytes::v5::PubRecReason) -> Result<()> {
        use rumqttc::v5::mqttbytes::v5::PubRecReason;
        match reason {
            PubRecReason::Success | PubRecReason::NoMatchingSubscribers => Ok(()),
            PubRecReason::NotAuthorized => Err(mqtt_publish_rejected(MqttErrorCategory::PermissionDenied, reason)),
            _ => Err(mqtt_publish_rejected(MqttErrorCategory::Protocol, reason)),
        }
    }

    fn check_publish_comp(reason: rumqttc::v5::mqttbytes::v5::PubCompReason) -> Result<()> {
        use rumqttc::v5::mqttbytes::v5::PubCompReason;
        match reason {
            PubCompReason::Success => Ok(()),
            _ => Err(mqtt_publish_rejected(MqttErrorCategory::Protocol, reason)),
        }
    }

    async fn publish_v311(
        profile: &MqttProfile,
        request: &MqttPublishRequest,
    ) -> Result<MqttPublishResult> {
        let (client, mut eventloop) = create_v311_client(profile)?;
        let qos = qos_v311(request.qos);
        async move {
            client
                .publish(&request.topic, qos, request.retain, request.payload.clone())
                .await
                .map_err(|error| mqtt_client_error("发布 MQTT 3.1.1 消息", error.to_string()))?;
            let mut connected = false;
            loop {
                match eventloop
                    .poll()
                    .await
                    .map_err(|error| mqtt_connection_error(error.to_string()))?
                {
                    Event::Incoming(Incoming::ConnAck(_)) => connected = true,
                    Event::Outgoing(Outgoing::Publish(packet_id))
                        if connected && qos == QoS::AtMostOnce =>
                    {
                        return Ok(MqttPublishResult {
                            topic: request.topic.clone(),
                            packet_id: nonzero_packet_id(packet_id),
                            qos: request.qos,
                        });
                    }
                    Event::Incoming(Incoming::PubAck(ack))
                        if connected && qos == QoS::AtLeastOnce =>
                    {
                        return Ok(MqttPublishResult {
                            topic: request.topic.clone(),
                            packet_id: Some(ack.pkid),
                            qos: request.qos,
                        });
                    }
                    Event::Incoming(Incoming::PubComp(ack))
                        if connected && qos == QoS::ExactlyOnce =>
                    {
                        return Ok(MqttPublishResult {
                            topic: request.topic.clone(),
                            packet_id: Some(ack.pkid),
                            qos: request.qos,
                        });
                    }
                    Event::Incoming(_) | Event::Outgoing(_) => {}
                }
            }
        }
        .await
    }

    async fn publish_v5(
        profile: &MqttProfile,
        request: &MqttPublishRequest,
    ) -> Result<MqttPublishResult> {
        let (client, mut eventloop) = create_v5_client(profile)?;
        let qos = qos_v5(request.qos);
        let properties = if request.user_properties.is_empty() {
            None
        } else {
            Some(rumqttc::v5::mqttbytes::v5::PublishProperties {
                user_properties: user_properties(request),
                ..Default::default()
            })
        };
        async move {
            match properties {
                Some(properties) => {
                    client
                        .publish_with_properties(
                            &request.topic,
                            qos,
                            request.retain,
                            bytes::Bytes::from(request.payload.clone()),
                            properties,
                        )
                        .await
                }
                None => {
                    client
                        .publish(
                            &request.topic,
                            qos,
                            request.retain,
                            bytes::Bytes::from(request.payload.clone()),
                        )
                        .await
                }
            }
            .map_err(|error| mqtt_client_error("发布 MQTT 5 消息", error.to_string()))?;
            let mut connected = false;
            loop {
                match eventloop
                    .poll()
                    .await
                    .map_err(|error| mqtt_connection_error(error.to_string()))?
                {
                    rumqttc::v5::Event::Incoming(rumqttc::v5::Incoming::ConnAck(_)) => {
                        connected = true
                    }
                    rumqttc::v5::Event::Outgoing(Outgoing::Publish(packet_id))
                        if connected && qos == rumqttc::v5::mqttbytes::QoS::AtMostOnce =>
                    {
                        return Ok(MqttPublishResult {
                            topic: request.topic.clone(),
                            packet_id: nonzero_packet_id(packet_id),
                            qos: request.qos,
                        });
                    }
                    rumqttc::v5::Event::Incoming(rumqttc::v5::Incoming::PubAck(ack))
                        if connected && qos == rumqttc::v5::mqttbytes::QoS::AtLeastOnce =>
                    {
                        check_publish_ack(ack.reason)?;
                        return Ok(MqttPublishResult {
                            topic: request.topic.clone(),
                            packet_id: Some(ack.pkid),
                            qos: request.qos,
                        });
                    }
                    rumqttc::v5::Event::Incoming(rumqttc::v5::Incoming::PubRec(ack))
                        if connected && qos == rumqttc::v5::mqttbytes::QoS::ExactlyOnce =>
                    {
                        check_publish_rec(ack.reason)?;
                    }
                    rumqttc::v5::Event::Incoming(rumqttc::v5::Incoming::PubComp(ack))
                        if connected && qos == rumqttc::v5::mqttbytes::QoS::ExactlyOnce =>
                    {
                        check_publish_comp(ack.reason)?;
                        return Ok(MqttPublishResult {
                            topic: request.topic.clone(),
                            packet_id: Some(ack.pkid),
                            qos: request.qos,
                        });
                    }
                    rumqttc::v5::Event::Incoming(_) | rumqttc::v5::Event::Outgoing(_) => {}
                }
            }
        }
        .await
    }

    #[cfg(test)]
    mod publish_reason_tests {
        use super::*;
        use rumqttc::v5::mqttbytes::v5::{PubAckReason, PubCompReason, PubRecReason};

        #[test]
        fn accepted_reasons_and_rejections_are_distinct() {
            assert!(check_publish_ack(PubAckReason::Success).is_ok());
            assert!(check_publish_ack(PubAckReason::NoMatchingSubscribers).is_ok());
            assert!(check_publish_rec(PubRecReason::Success).is_ok());
            assert!(check_publish_rec(PubRecReason::NoMatchingSubscribers).is_ok());
            assert!(check_publish_comp(PubCompReason::Success).is_ok());
            for error in [
                check_publish_ack(PubAckReason::NotAuthorized),
                check_publish_rec(PubRecReason::NotAuthorized),
            ] {
                assert!(matches!(error, Err(DomainError::Mqtt(error))
                    if error.category == MqttErrorCategory::PermissionDenied && !error.retryable));
            }
            for error in [
                check_publish_ack(PubAckReason::QuotaExceeded),
                check_publish_rec(PubRecReason::TopicNameInvalid),
                check_publish_comp(PubCompReason::PacketIdentifierNotFound),
            ] {
                assert!(matches!(error, Err(DomainError::Mqtt(error))
                    if error.category == MqttErrorCategory::Protocol && !error.retryable));
            }
        }
    }
