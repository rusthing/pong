use robotech::macros::dic;
use strum::{AsRefStr, Display, EnumString};

/// 拨测协议；数据库使用 INT2，判别值上线后保持稳定。
#[dic(default = Tcp)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, AsRefStr, Display, EnumString)]
#[strum(serialize_all = "kebab-case")]
pub enum ProbeProtocol {
    /// ICMP Echo，检查主机网络可达性与 RTT。
    Icmp = 0,
    /// TCP 端口连接。
    Tcp = 1,
    /// HTTP/HTTPS 请求与响应断言。
    Http = 2,
    /// DNS 记录解析与期望记录断言。
    Dns = 3,
    /// TLS 握手、证书链与有效期检查。
    Tls = 4,
}

impl ProbeProtocol {
    /// 全部协议，用于启动校验与测试。
    pub const ALL: [Self; 5] = [Self::Icmp, Self::Tcp, Self::Http, Self::Dns, Self::Tls];

    /// 中文名。
    pub const fn name_cn(self) -> &'static str {
        match self {
            Self::Icmp => "ICMP",
            Self::Tcp => "TCP",
            Self::Http => "HTTP",
            Self::Dns => "DNS",
            Self::Tls => "TLS 证书",
        }
    }
}
