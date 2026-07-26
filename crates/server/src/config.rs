use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    str::FromStr,
};
#[derive(Debug, Eq, PartialEq)]
pub struct ServerConfig {
    socket: SocketAddr,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            socket: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), 8080),
        }
    }
}

impl ServerConfig {
    pub fn new(ip: &str, port: u16) -> Self {
        let ip = IpAddr::V4(Ipv4Addr::from_str(ip).expect("Valid IPv4 !"));
        ServerConfig {
            socket: SocketAddr::new(ip, port),
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.socket
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_default() {
        assert_eq!(
            ServerConfig::default(),
            ServerConfig::new("127.0.0.1", 8080)
        );
    }

    #[test]
    fn test_new_config() {
        let expected_addr = ServerConfig {
            socket: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), 9090),
        };
        assert_eq!(expected_addr, ServerConfig::new("192.168.1.50", 9090));
    }
}

