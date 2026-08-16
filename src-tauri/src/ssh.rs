use crate::config::AppConfig;
use russh::{client, keys::PublicKey, Channel, Disconnect};
use std::{io, sync::Arc, time::Duration};
use thiserror::Error;
use tokio::time::timeout;

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(12);
const CHANNEL_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone)]
pub struct AcceptAnyServerKey;

impl client::Handler for AcceptAnyServerKey {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKey,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

pub type SshHandle = client::Handle<AcceptAnyServerKey>;

pub async fn connect(config: &AppConfig) -> Result<SshHandle, SshError> {
    let client_config = client::Config {
        inactivity_timeout: Some(Duration::from_secs(90)),
        keepalive_interval: Some(Duration::from_secs(20)),
        keepalive_max: 3,
        nodelay: true,
        ..Default::default()
    };
    let address = (config.host.as_str(), config.ssh_port);
    let mut handle = timeout(
        CONNECTION_TIMEOUT,
        client::connect(Arc::new(client_config), address, AcceptAnyServerKey),
    )
    .await
    .map_err(|_| SshError::ConnectionTimeout)?
    .map_err(SshError::Protocol)?;

    let authentication = timeout(
        CONNECTION_TIMEOUT,
        handle.authenticate_password(&config.username, &config.password),
    )
    .await
    .map_err(|_| SshError::AuthenticationTimeout)?
    .map_err(SshError::Protocol)?;

    if !authentication.success() {
        return Err(SshError::AuthenticationRejected);
    }
    Ok(handle)
}

pub async fn open_remote(
    handle: &SshHandle,
    remote_port: u16,
    originator_port: u16,
) -> Result<Channel<client::Msg>, SshError> {
    timeout(
        CHANNEL_TIMEOUT,
        handle.channel_open_direct_tcpip(
            "127.0.0.1",
            u32::from(remote_port),
            "127.0.0.1",
            u32::from(originator_port),
        ),
    )
    .await
    .map_err(|_| SshError::RemoteTimeout(remote_port))?
    .map_err(|_| SshError::RemoteUnavailable(remote_port))
}

pub async fn disconnect(handle: &SshHandle) {
    let _ = handle
        .disconnect(
            Disconnect::ByApplication,
            "Forward in Tray stopped",
            "zh-CN",
        )
        .await;
}

#[derive(Debug, Error)]
pub enum SshError {
    #[error("连接 SSH 服务器超时")]
    ConnectionTimeout,
    #[error("SSH 登录超时")]
    AuthenticationTimeout,
    #[error("用户名或密码错误，SSH 登录被拒绝")]
    AuthenticationRejected,
    #[error("远程端口 {0} 连接超时")]
    RemoteTimeout(u16),
    #[error("无法通过 SSH 访问远程端口 {0}")]
    RemoteUnavailable(u16),
    #[error("SSH 连接失败：{0}")]
    Protocol(#[from] russh::Error),
    #[error("网络读写失败：{0}")]
    Io(#[from] io::Error),
}
