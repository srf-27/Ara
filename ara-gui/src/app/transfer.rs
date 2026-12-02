use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use super::{session, AraApp, Phase};

impl AraApp {
    pub(super) fn send_target(&self) -> Result<SocketAddr, &'static str> {
        if !self.can_tunnel {
            return Err("发送文件需要以管理员身份启动，并加入房间或建立直连");
        }
        if self.phase != Phase::Connected || !self.tun_ready {
            return Err("连接并启用虚拟网卡后可以发送");
        }
        if self.sending {
            return Err("当前文件正在发送");
        }
        let vip: Ipv4Addr = self
            .transfer_target
            .trim()
            .parse()
            .map_err(|_| "请选择成员或填写目标虚拟 IP 地址")?;
        if Some(vip) == self.vip {
            return Err("目标不能是本机虚拟 IP 地址");
        }
        if !std::path::Path::new(&self.transfer_file).is_file() {
            return Err("请选择有效的文件");
        }
        Ok(SocketAddr::new(
            IpAddr::V4(vip),
            ara::transfer::TRANSFER_PORT,
        ))
    }

    pub(super) fn send_file(&mut self) {
        let Ok(addr) = self.send_target() else { return };
        let file = PathBuf::from(&self.transfer_file);
        if let Some(session) = &self.session {
            self.send_label = format!(
                "{} → {}",
                file.file_name().unwrap_or_default().to_string_lossy(),
                self.recipient_label(addr.ip())
            );
            self.send_stage = None;
            self.send_result = "正在准备文件…".into();
            self.sending = session
                .requests
                .send(session::Request::Send(addr, file))
                .is_ok();
            if !self.sending {
                self.send_result = "发送失败：会话已结束".into();
            }
        }
    }

    pub(super) fn recipient_label(&self, ip: IpAddr) -> String {
        match self
            .members
            .iter()
            .find(|peer| IpAddr::V4(peer.virtual_ip) == ip)
        {
            Some(peer) if !peer.nickname.is_empty() => format!("{} · {ip}", peer.nickname),
            _ => ip.to_string(),
        }
    }
}
