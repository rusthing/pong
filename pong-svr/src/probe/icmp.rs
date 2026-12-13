//! ICMP Echo 探测。
//!
//! 每次尝试使用独立的同步 socket，并把阻塞收发放入 `spawn_blocking`。
//! 收到无关 ICMP 包时继续等待，直到匹配本包的 id/seq 或剩余预算耗尽。

use crate::probe::config::IcmpConfig;
use crate::probe::network_common::{
    FailureKind, FailureSummary, ProbeStats, classify_io, elapsed_ms, error_outcome,
    protocol_detail, remaining, resolve_host, wait_interval,
};
use crate::probe::outcome::ProbeOutcome;
use crate::probe::quality::apply_quality;
use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

const ICMP_ECHO_REQUEST_V4: u8 = 8;
const ICMP_ECHO_REPLY_V4: u8 = 0;
const ICMP_ECHO_REQUEST_V6: u8 = 128;
const ICMP_ECHO_REPLY_V6: u8 = 129;
const ICMP_CODE_ECHO: u8 = 0;
const ICMP_HEADER_LEN: usize = 8;
const ICMP_PAYLOAD_LEN: usize = 32;
const RECEIVE_BUFFER_LEN: usize = 2_048;

static NEXT_ECHO_ID: AtomicU16 = AtomicU16::new(1);

/// 执行一轮 ICMP Echo 探测。
pub async fn probe_icmp(config: &IcmpConfig, timeout: Duration) -> anyhow::Result<ProbeOutcome> {
    let started = Instant::now();
    let detail = protocol_detail("icmp");
    let mut stats = ProbeStats::default();
    let mut failures = FailureSummary::default();

    let addresses = match resolve_host(&config.host, 0, remaining(started, timeout)).await {
        Ok(addresses) => addresses,
        Err(kind) => {
            return Ok(error_outcome(started, &stats, detail, kind));
        }
    };
    let Some(target) = addresses.first().copied() else {
        return Ok(error_outcome(started, &stats, detail, FailureKind::Dns));
    };

    for sequence in 0..config.packets {
        if sequence > 0 {
            let can_continue = wait_interval(
                started,
                timeout,
                Duration::from_millis(config.packet_interval_ms),
                &mut failures,
            )
            .await;
            if !can_continue {
                break;
            }
        }

        let budget = remaining(started, timeout);
        if budget.is_zero() {
            failures.record(FailureKind::Timeout);
            break;
        }

        stats.record_attempt();
        let id = NEXT_ECHO_ID.fetch_add(1, Ordering::Relaxed);
        let seq = sequence as u16;
        let blocking_target = target;
        let receive =
            tokio::task::spawn_blocking(move || ping_once(blocking_target, id, seq, budget));

        match tokio::time::timeout(budget, receive).await {
            Ok(Ok(Ok(rtt_ms))) => stats.record_success(rtt_ms),
            Ok(Ok(Err(error))) => {
                failures.record(classify_io(&error));
            }
            Ok(Err(_)) => failures.record(FailureKind::Network),
            Err(_) => failures.record(FailureKind::Timeout),
        }

        if remaining(started, timeout).is_zero() {
            break;
        }
    }

    if stats.received == 0 {
        return Ok(error_outcome(started, &stats, detail, failures.dominant()));
    }

    let outcome = ProbeOutcome::healthy(elapsed_ms(started), stats.metrics(), detail);
    Ok(apply_quality(outcome, &config.quality))
}

/// 同步执行单个 Echo 请求并等待匹配回复。
fn ping_once(target: SocketAddr, id: u16, seq: u16, budget: Duration) -> io::Result<f64> {
    let deadline = Instant::now() + budget;
    let socket = open_echo_socket(target)?;
    socket.connect(&target.into())?;
    socket.set_write_timeout(Some(budget))?;

    let local = socket.local_addr()?.as_socket();
    let source = local
        .map(|address| address.ip())
        .unwrap_or(IpAddr::V6(Ipv6Addr::UNSPECIFIED));
    let source = if target.is_ipv6() && source.is_unspecified() {
        udp_route_source(target)?
    } else {
        source
    };
    let request = build_echo_request(target.ip(), source, id, seq);
    let send_started = Instant::now();
    let sent = socket.send(&request)?;
    if sent != request.len() {
        return Err(io::Error::new(io::ErrorKind::WriteZero, "short ICMP send"));
    }

    // Linux/macOS 的 ICMP datagram socket 可能在 send 后才分配内核 id。
    let mapped_id = socket
        .local_addr()
        .ok()
        .and_then(|address| address.as_socket())
        .map(|address| match address {
            SocketAddr::V4(address) => address.port(),
            SocketAddr::V6(address) => address.port(),
        })
        .filter(|port| *port != 0);

    let mut buffer = [MaybeUninit::<u8>::uninit(); RECEIVE_BUFFER_LEN];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "ICMP reply deadline exceeded",
            ));
        }
        socket.set_read_timeout(Some(left))?;

        match socket.recv_from(&mut buffer) {
            Ok((len, _)) => {
                // SAFETY: recv_from 成功时已初始化缓冲区前 len 字节。
                let packet =
                    unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), len) };
                if parse_echo_reply(target.ip(), packet, id, mapped_id, seq) {
                    return Ok(send_started.elapsed().as_secs_f64() * 1000.0);
                }
                // 别人的 Echo、其它 seq 或错误包：继续读到本次截止时间。
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                if Instant::now() >= deadline {
                    return Err(error);
                }
                // 某些平台会按较粗粒度向上取整超时；用剩余时间继续等待。
            }
            Err(error) => return Err(error),
        }
    }
}

/// 优先使用 raw ICMP；无 raw 权限时尝试系统允许的 ICMP datagram socket。
fn open_echo_socket(target: SocketAddr) -> io::Result<Socket> {
    let (domain, protocol) = if target.is_ipv4() {
        (Domain::IPV4, Protocol::ICMPV4)
    } else {
        (Domain::IPV6, Protocol::ICMPV6)
    };

    // SOCK_RAW 在 Windows 与主流 Unix 上均为 3；socket2 0.6 的 `RAW`
    // 常量只在启用其非默认 `all` feature 时提供，这里不修改依赖特性。
    let raw_type = Type::from(3);
    match Socket::new(domain, raw_type, Some(protocol)) {
        Ok(socket) => Ok(socket),
        Err(raw_error) => match Socket::new(domain, Type::DGRAM, Some(protocol)) {
            Ok(socket) => Ok(socket),
            Err(datagram_error) if datagram_error.kind() == io::ErrorKind::PermissionDenied => {
                Err(datagram_error)
            }
            Err(_) => Err(raw_error),
        },
    }
}

/// 不发送 UDP 数据，只让内核路由选择 IPv6 源地址以计算伪首部校验和。
fn udp_route_source(target: SocketAddr) -> io::Result<IpAddr> {
    let domain = if target.is_ipv4() {
        Domain::IPV4
    } else {
        Domain::IPV6
    };
    let socket = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
    socket.connect(&target.into())?;
    socket
        .local_addr()?
        .as_socket()
        .map(|address| address.ip())
        .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "no route source"))
}

/// 构造 ICMPv4/ICMPv6 Echo Request（不包含 IPv4 头）。
fn build_echo_request(target: IpAddr, source: IpAddr, id: u16, seq: u16) -> Vec<u8> {
    let (message_type, checksum) = match target {
        IpAddr::V4(_) => (ICMP_ECHO_REQUEST_V4, None),
        IpAddr::V6(_) => (ICMP_ECHO_REQUEST_V6, Some((source, target))),
    };
    build_echo_message(message_type, id, seq, checksum)
}

fn build_echo_message(
    message_type: u8,
    id: u16,
    seq: u16,
    pseudo: Option<(IpAddr, IpAddr)>,
) -> Vec<u8> {
    let mut packet = vec![0u8; ICMP_HEADER_LEN + ICMP_PAYLOAD_LEN];
    packet[0] = message_type;
    packet[1] = ICMP_CODE_ECHO;
    packet[4..6].copy_from_slice(&id.to_be_bytes());
    packet[6..8].copy_from_slice(&seq.to_be_bytes());
    for (index, byte) in packet[ICMP_HEADER_LEN..].iter_mut().enumerate() {
        *byte = b'p'.wrapping_add((index % 23) as u8);
    }

    let checksum = match pseudo {
        Some((source, destination)) => icmpv6_checksum(source, destination, &packet),
        None => internet_checksum(&packet),
    };
    packet[2..4].copy_from_slice(&checksum.to_be_bytes());
    packet
}

/// 校验回包类型、code、id 和 seq。`mapped_id` 兼容 ping socket 的内核 id 映射。
fn parse_echo_reply(
    target: IpAddr,
    packet: &[u8],
    expected_id: u16,
    mapped_id: Option<u16>,
    expected_seq: u16,
) -> bool {
    let Some(message) = icmp_message_bytes(target, packet) else {
        return false;
    };
    if message.len() < ICMP_HEADER_LEN {
        return false;
    }
    let expected_type = if target.is_ipv4() {
        ICMP_ECHO_REPLY_V4
    } else {
        ICMP_ECHO_REPLY_V6
    };
    if message[0] != expected_type || message[1] != ICMP_CODE_ECHO {
        return false;
    }
    let id = u16::from_be_bytes([message[4], message[5]]);
    let seq = u16::from_be_bytes([message[6], message[7]]);
    let id_matches = id == expected_id || mapped_id.is_some_and(|mapped| id == mapped);
    id_matches && seq == expected_seq
}

/// IPv4 raw socket 的收包通常带 IP 头；IPv6 与部分平台则直接返回 ICMP 消息。
fn icmp_message_bytes(target: IpAddr, packet: &[u8]) -> Option<&[u8]> {
    if target.is_ipv4() && packet.first().is_some_and(|first| first >> 4 == 4) {
        let header_len = usize::from(packet[0] & 0x0f) * 4;
        if header_len < 20 || packet.len() < header_len + ICMP_HEADER_LEN {
            return None;
        }
        Some(&packet[header_len..])
    } else if target.is_ipv6() && packet.first().is_some_and(|first| first >> 4 == 6) {
        // 少数平台可能返回 IPv6 头；基础头固定 40 字节，常规 Echo 无扩展头。
        let header_len = 40;
        if packet.len() < header_len + ICMP_HEADER_LEN {
            return None;
        }
        Some(&packet[header_len..])
    } else {
        Some(packet)
    }
}

/// RFC 1071 互联网校验和；返回值可直接写入校验和字段。
fn internet_checksum(data: &[u8]) -> u16 {
    let mut sum = 0u32;
    let mut index = 0;
    while index + 1 < data.len() {
        sum += u32::from(u16::from_be_bytes([data[index], data[index + 1]]));
        index += 2;
    }
    if let Some(last) = data.get(index) {
        sum += u32::from(*last) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

/// ICMPv6 校验和包含 IPv6 伪首部和 next header 58。
fn icmpv6_checksum(source: IpAddr, destination: IpAddr, message: &[u8]) -> u16 {
    let (IpAddr::V6(source), IpAddr::V6(destination)) = (source, destination) else {
        return 0;
    };
    let mut pseudo = Vec::with_capacity(40 + message.len());
    pseudo.extend_from_slice(&source.octets());
    pseudo.extend_from_slice(&destination.octets());
    pseudo.extend_from_slice(&(message.len() as u32).to_be_bytes());
    pseudo.extend_from_slice(&[0, 0, 0, 58]);
    pseudo.extend_from_slice(message);
    internet_checksum(&pseudo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn ipv4() -> IpAddr {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    }

    fn ipv6() -> IpAddr {
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    }

    #[test]
    fn checksum_handles_even_and_odd_lengths() {
        assert_eq!(internet_checksum(&[0x12, 0x34]), 0xedcb);
        assert_eq!(internet_checksum(&[0xff, 0xff]), 0x0000);
        assert_eq!(internet_checksum(&[0xab]), 0x54ff);

        let packet = build_echo_request(ipv4(), ipv4(), 0x1234, 7);
        assert_eq!(internet_checksum(&packet), 0);
    }

    #[test]
    fn icmpv6_checksum_uses_pseudo_header() {
        let source = "2001:db8::1".parse().unwrap();
        let destination = "2001:db8::2".parse().unwrap();
        let mut packet = build_echo_request(destination, source, 9, 2);
        assert_eq!(icmpv6_checksum(source, destination, &packet), 0);
        packet[8] ^= 0x01;
        assert_ne!(icmpv6_checksum(source, destination, &packet), 0);
    }

    #[test]
    fn builds_echo_ids_sequences_and_payload() {
        let packet = build_echo_request(ipv4(), ipv4(), 0xabcd, 42);
        assert_eq!(packet[0], ICMP_ECHO_REQUEST_V4);
        assert_eq!(packet[1], 0);
        assert_eq!(&packet[4..6], &0xabcdu16.to_be_bytes());
        assert_eq!(&packet[6..8], &42u16.to_be_bytes());
        assert_eq!(packet.len(), ICMP_HEADER_LEN + ICMP_PAYLOAD_LEN);

        let packet = build_echo_request(ipv6(), ipv6(), 1, 2);
        assert_eq!(packet[0], ICMP_ECHO_REQUEST_V6);
    }

    #[test]
    fn matching_accepts_only_echo_reply_with_same_id_and_seq() {
        let request = build_echo_request(ipv4(), ipv4(), 0x1111, 5);
        let mut reply = request.clone();
        reply[0] = ICMP_ECHO_REPLY_V4;
        assert!(parse_echo_reply(ipv4(), &reply, 0x1111, None, 5));
        assert!(!parse_echo_reply(ipv4(), &reply, 0x1111, None, 6));
        assert!(!parse_echo_reply(ipv4(), &reply, 0x2222, None, 5));
        assert!(!parse_echo_reply(ipv4(), &request, 0x1111, None, 5));

        reply[1] = 3;
        assert!(!parse_echo_reply(ipv4(), &reply, 0x1111, None, 5));
    }

    #[test]
    fn matching_skips_ipv4_header_and_unrelated_packets() {
        let request = build_echo_request(ipv4(), ipv4(), 7, 3);
        let mut reply = request;
        reply[0] = ICMP_ECHO_REPLY_V4;

        let mut ip_packet = vec![0x45, 0, 0, 0, 0, 0, 0, 0, 64, 1, 0, 0];
        ip_packet.extend_from_slice(&[0; 8]);
        ip_packet.extend_from_slice(&reply);
        assert!(parse_echo_reply(ipv4(), &ip_packet, 7, None, 3));

        let mut other = ip_packet.clone();
        let offset = 20 + 6;
        other[offset..offset + 2].copy_from_slice(&9u16.to_be_bytes());
        assert!(!parse_echo_reply(ipv4(), &other, 7, None, 3));
        assert!(!parse_echo_reply(ipv4(), &[0x45], 7, None, 3));
    }

    #[test]
    fn matching_supports_ipv6_and_kernel_mapped_id() {
        let source = "::1".parse().unwrap();
        let destination = "::1".parse().unwrap();
        let mut reply = build_echo_request(destination, source, 100, 8);
        reply[0] = ICMP_ECHO_REPLY_V6;
        assert!(parse_echo_reply(ipv6(), &reply, 100, None, 8));
        assert!(!parse_echo_reply(ipv6(), &reply, 101, None, 8));
        assert!(parse_echo_reply(ipv6(), &reply, 100, Some(100), 8));

        let mut mapped = reply.clone();
        mapped[4..6].copy_from_slice(&555u16.to_be_bytes());
        assert!(parse_echo_reply(ipv6(), &mapped, 100, Some(555), 8));
        assert!(!parse_echo_reply(ipv6(), &mapped, 100, None, 8));
    }

    #[test]
    fn invalid_or_short_packets_are_ignored() {
        assert!(!parse_echo_reply(ipv4(), &[], 1, None, 1));
        assert!(!parse_echo_reply(ipv6(), &[129, 0], 1, None, 1));
        assert!(!parse_echo_reply(ipv4(), &[0x45, 0, 0], 1, None, 1));
    }
}
