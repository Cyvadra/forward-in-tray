use crate::{
    config::{AppConfig, ConfigStore},
    tunnel::{ConnectionStatus, PreparedTunnel, RunningTunnel, ValidatedTunnel},
};
use std::{sync::Arc, time::Duration};
use tauri::{AppHandle, Emitter};
use tokio::sync::{watch, Mutex};

pub struct TunnelController {
    store: Arc<ConfigStore>,
    operation: Mutex<()>,
    running: Mutex<Option<RunningTunnel>>,
    active_config: Mutex<Option<AppConfig>>,
    status_tx: watch::Sender<ConnectionStatus>,
}

impl TunnelController {
    pub fn new(store: Arc<ConfigStore>) -> Arc<Self> {
        let (status_tx, _) = watch::channel(ConnectionStatus::Unconfigured);
        Arc::new(Self {
            store,
            operation: Mutex::new(()),
            running: Mutex::new(None),
            active_config: Mutex::new(None),
            status_tx,
        })
    }

    pub fn store(&self) -> &ConfigStore {
        &self.store
    }

    pub fn subscribe(&self) -> watch::Receiver<ConnectionStatus> {
        self.status_tx.subscribe()
    }

    pub fn status(&self) -> ConnectionStatus {
        self.status_tx.borrow().clone()
    }

    pub async fn active_config(&self) -> Option<AppConfig> {
        self.active_config.lock().await.clone()
    }

    pub async fn test_save_and_connect(&self, config: AppConfig) -> Result<(), String> {
        let _guard = self.operation.lock().await;
        self.set_status(ConnectionStatus::Connecting);
        config.validate().map_err(|error| error.to_string())?;

        let current_ports = self
            .active_config
            .lock()
            .await
            .as_ref()
            .map(|active| {
                active
                    .mappings
                    .iter()
                    .map(|mapping| mapping.local_port)
                    .collect::<std::collections::HashSet<_>>()
            })
            .unwrap_or_default();
        for mapping in &config.mappings {
            if current_ports.contains(&mapping.local_port) {
                continue;
            }
            tokio::net::TcpListener::bind(("127.0.0.1", mapping.local_port))
                .await
                .map_err(|error| format!("本地端口 {} 不可用：{error}", mapping.local_port))?;
        }

        let validated = match ValidatedTunnel::validate(config.clone()).await {
            Ok(validated) => validated,
            Err(error) => {
                self.set_status(ConnectionStatus::Error(error.to_string()));
                return Err(error.to_string());
            }
        };

        let old_config = self.active_config.lock().await.clone();
        self.stop_running().await;
        let prepared = match validated.bind().await {
            Ok(prepared) => prepared,
            Err(error) => {
                self.restore(old_config).await;
                return Err(error.to_string());
            }
        };

        if let Err(error) = self.store.save(&config) {
            drop(prepared);
            self.restore(old_config).await;
            return Err(error.to_string());
        }

        self.install(prepared).await;
        Ok(())
    }

    pub async fn connect_saved(&self) -> Result<(), String> {
        let _guard = self.operation.lock().await;
        let config = self.store.load().map_err(|error| error.to_string())?;
        self.set_status(ConnectionStatus::Connecting);
        let prepared = match PreparedTunnel::prepare(config).await {
            Ok(prepared) => prepared,
            Err(error) => {
                let message = error.to_string();
                self.set_status(ConnectionStatus::Reconnecting(message.clone()));
                return Err(message);
            }
        };
        self.install(prepared).await;
        Ok(())
    }

    pub async fn shutdown(&self) {
        let _guard = self.operation.lock().await;
        self.stop_running().await;
    }

    pub fn start_supervisor(self: &Arc<Self>) {
        let controller = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut delay = Duration::from_secs(2);
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let task_finished = controller
                    .running
                    .lock()
                    .await
                    .as_ref()
                    .is_some_and(RunningTunnel::is_finished);
                let waiting_for_retry =
                    matches!(controller.status(), ConnectionStatus::Reconnecting(_));
                if !task_finished && !waiting_for_retry {
                    continue;
                }

                if task_finished {
                    controller
                        .set_status(ConnectionStatus::Reconnecting("SSH 连接已断开".to_owned()));
                    controller.stop_running().await;
                }
                tokio::time::sleep(delay).await;
                match controller.connect_saved().await {
                    Ok(()) => delay = Duration::from_secs(2),
                    Err(error) => {
                        controller.set_status(ConnectionStatus::Reconnecting(error));
                        delay = (delay * 2).min(Duration::from_secs(60));
                    }
                }
            }
        });
    }

    fn set_status(&self, status: ConnectionStatus) {
        let _ = self.status_tx.send(status);
    }

    async fn install(&self, prepared: PreparedTunnel) {
        *self.active_config.lock().await = Some(prepared.config().clone());
        *self.running.lock().await = Some(prepared.start(self.status_tx.clone()));
    }

    async fn stop_running(&self) {
        if let Some(running) = self.running.lock().await.take() {
            running.stop().await;
        }
    }

    async fn restore(&self, config: Option<AppConfig>) {
        if let Some(config) = config {
            match PreparedTunnel::prepare(config).await {
                Ok(prepared) => self.install(prepared).await,
                Err(error) => self.set_status(ConnectionStatus::Error(error.to_string())),
            }
        } else {
            self.set_status(ConnectionStatus::Unconfigured);
        }
    }
}

pub fn forward_status_events(app: AppHandle, mut receiver: watch::Receiver<ConnectionStatus>) {
    tauri::async_runtime::spawn(async move {
        loop {
            let status = receiver.borrow_and_update().clone();
            let _ = app.emit("connection-status", status);
            if receiver.changed().await.is_err() {
                break;
            }
        }
    });
}
