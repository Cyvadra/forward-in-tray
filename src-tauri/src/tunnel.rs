use crate::{
    config::{AppConfig, PortMapping},
    ssh::{self, SshError, SshHandle},
};
use serde::Serialize;
use std::{io, sync::Arc};
use thiserror::Error;
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::watch,
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "message")]
pub enum ConnectionStatus {
    Unconfigured,
    Connecting,
    Connected,
    Reconnecting(String),
    Error(String),
}

impl ConnectionStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Unconfigured => "未配置".to_owned(),
            Self::Connecting => "正在连接".to_owned(),
            Self::Connected => "已连接".to_owned(),
            Self::Reconnecting(message) => format!("重连中：{message}"),
            Self::Error(message) => format!("错误：{message}"),
        }
    }
}

pub struct PreparedTunnel {
    pub config: AppConfig,
    listeners: Vec<(PortMapping, TcpListener)>,
    ssh: SshHandle,
}

pub struct ValidatedTunnel {
    config: AppConfig,
    ssh: SshHandle,
}

impl PreparedTunnel {
    pub async fn prepare(config: AppConfig) -> Result<Self, TunnelError> {
        config.validate().map_err(TunnelError::Config)?;
        let listeners = bind_listeners(&config).await?;
        let ssh = validate_ssh(&config).await?;
        Ok(Self {
            config,
            listeners,
            ssh,
        })
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn start(self, status_tx: watch::Sender<ConnectionStatus>) -> RunningTunnel {
        let cancellation = CancellationToken::new();
        let child_cancellation = cancellation.clone();
        let task = tokio::spawn(async move {
            let _ = status_tx.send(ConnectionStatus::Connected);
            run_listeners(self.listeners, self.ssh, child_cancellation).await
        });
        RunningTunnel { cancellation, task }
    }
}

impl ValidatedTunnel {
    pub async fn validate(config: AppConfig) -> Result<Self, TunnelError> {
        config.validate().map_err(TunnelError::Config)?;
        let ssh = validate_ssh(&config).await?;
        Ok(Self { config, ssh })
    }

    pub async fn bind(self) -> Result<PreparedTunnel, TunnelError> {
        let listeners = bind_listeners(&self.config).await?;
        Ok(PreparedTunnel {
            config: self.config,
            listeners,
            ssh: self.ssh,
        })
    }
}

async fn bind_listeners(
    config: &AppConfig,
) -> Result<Vec<(PortMapping, TcpListener)>, TunnelError> {
    let mut listeners = Vec::with_capacity(config.mappings.len());
    for mapping in &config.mappings {
        let listener = TcpListener::bind(("127.0.0.1", mapping.local_port))
            .await
            .map_err(|source| TunnelError::LocalPort {
                port: mapping.local_port,
                source,
            })?;
        listeners.push((mapping.clone(), listener));
    }
    Ok(listeners)
}

async fn validate_ssh(config: &AppConfig) -> Result<SshHandle, TunnelError> {
    let ssh = ssh::connect(config).await?;
    for mapping in &config.mappings {
        let channel = ssh::open_remote(&ssh, mapping.remote_port, mapping.local_port).await?;
        channel.close().await.map_err(SshError::Protocol)?;
    }
    Ok(ssh)
}

pub struct RunningTunnel {
    cancellation: CancellationToken,
    task: tokio::task::JoinHandle<Result<(), TunnelError>>,
}

impl RunningTunnel {
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    pub async fn stop(self) {
        self.cancellation.cancel();
        let _ = self.task.await;
    }
}

async fn run_listeners(
    listeners: Vec<(PortMapping, TcpListener)>,
    ssh: SshHandle,
    cancellation: CancellationToken,
) -> Result<(), TunnelError> {
    let ssh = Arc::new(ssh);
    let mut tasks = JoinSet::new();
    for (mapping, listener) in listeners {
        let ssh = ssh.clone();
        let cancellation = cancellation.clone();
        tasks.spawn(async move { accept_connections(listener, mapping, ssh, cancellation).await });
    }

    tokio::select! {
        _ = cancellation.cancelled() => {}
        _ = wait_for_disconnect(&ssh) => {
            cancellation.cancel();
            tasks.shutdown().await;
            return Err(TunnelError::Task("SSH 连接已断开".to_owned()));
        }
        result = tasks.join_next() => {
            if let Some(result) = result {
                result.map_err(|error| TunnelError::Task(error.to_string()))??;
            }
        }
    }
    cancellation.cancel();
    tasks.shutdown().await;
    ssh::disconnect(&ssh).await;
    Ok(())
}

async fn wait_for_disconnect(ssh: &SshHandle) {
    while !ssh.is_closed() {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

async fn accept_connections(
    listener: TcpListener,
    mapping: PortMapping,
    ssh: Arc<SshHandle>,
    cancellation: CancellationToken,
) -> Result<(), TunnelError> {
    loop {
        let accepted = tokio::select! {
            _ = cancellation.cancelled() => return Ok(()),
            result = listener.accept() => result,
        }?;
        let (local_stream, peer) = accepted;
        let ssh = ssh.clone();
        let mapping = mapping.clone();
        tauri::async_runtime::spawn(async move {
            let _ = forward_connection(local_stream, peer.port(), mapping, ssh).await;
        });
    }
}

async fn forward_connection(
    mut local_stream: TcpStream,
    originator_port: u16,
    mapping: PortMapping,
    ssh: Arc<SshHandle>,
) -> Result<(), TunnelError> {
    let channel = ssh::open_remote(&ssh, mapping.remote_port, originator_port).await?;
    let mut remote_stream = channel.into_stream();
    copy_bidirectional(&mut local_stream, &mut remote_stream).await?;
    Ok(())
}

#[derive(Debug, Error)]
pub enum TunnelError {
    #[error("{0}")]
    Config(#[from] crate::config::ConfigError),
    #[error("本地端口 {port} 不可用：{source}")]
    LocalPort { port: u16, source: io::Error },
    #[error("{0}")]
    Ssh(#[from] SshError),
    #[error("本地网络错误：{0}")]
    Io(#[from] io::Error),
    #[error("转发任务异常结束：{0}")]
    Task(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn reports_an_occupied_local_port() {
        let occupied = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = occupied.local_addr().unwrap().port();
        let mut config = AppConfig {
            host: "127.0.0.1".to_owned(),
            password: "password".to_owned(),
            ..AppConfig::default()
        };
        config.mappings[0].local_port = port;

        let error = match PreparedTunnel::prepare(config).await {
            Ok(_) => panic!("被占用的端口不应通过验证"),
            Err(error) => error,
        };
        assert!(error
            .to_string()
            .starts_with(&format!("本地端口 {port} 不可用")));
    }

    #[test]
    fn status_labels_are_chinese_and_actionable() {
        assert_eq!(ConnectionStatus::Connected.label(), "已连接");
        assert_eq!(
            ConnectionStatus::Reconnecting("网络中断".to_owned()).label(),
            "重连中：网络中断"
        );
    }
}
