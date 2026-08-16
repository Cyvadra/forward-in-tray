import { createIcons, Eye, EyeOff, Plus, Save, Trash2 } from "lucide";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./styles.css";
import { createDefaultConfig, createDefaultMapping } from "./types";
import type { AppConfig, ConnectionStatus } from "./types";

let config: AppConfig = createDefaultConfig();
let passwordVisible = false;
let submitting = false;
let connectionStatus: ConnectionStatus = { kind: "unconfigured" };
let submitMessage = "保存前将检查本地端口、SSH 登录和远程服务。";

const app = requireElement<HTMLDivElement>("#app");

function render(): void {
  app.innerHTML = `
    <main class="app-shell">
      <form id="settings-form" novalidate>
        <section class="form-section" aria-labelledby="server-heading">
          <div class="section-heading">
            <div>
              <span class="section-index">01</span>
              <h2 id="server-heading">远端服务器</h2>
            </div>
            <span class="status-badge status-${connectionStatus.kind}"><span class="status-dot"></span>${escapeHtml(statusLabel(connectionStatus))}</span>
          </div>

          <div class="server-grid">
            <label class="field field-host">
              <span>服务器地址</span>
              <input name="host" value="${escapeAttribute(config.host)}" autocomplete="hostname" placeholder="例如 203.0.113.10" required />
            </label>
            <label class="field">
              <span>SSH 端口</span>
              <input name="sshPort" type="number" min="1" max="65535" value="${config.sshPort}" required />
            </label>
            <label class="field">
              <span>用户名</span>
              <input name="username" value="${escapeAttribute(config.username)}" autocomplete="username" required />
            </label>
            <label class="field field-password">
              <span>密码</span>
              <div class="input-with-action">
                <input name="password" type="${passwordVisible ? "text" : "password"}" value="${escapeAttribute(config.password)}" autocomplete="current-password" required />
                <button class="icon-button password-toggle" type="button" title="${passwordVisible ? "隐藏密码" : "显示密码"}" aria-label="${passwordVisible ? "隐藏密码" : "显示密码"}">
                  <i data-lucide="${passwordVisible ? "eye-off" : "eye"}"></i>
                </button>
              </div>
            </label>
          </div>
        </section>

        <section class="form-section" aria-labelledby="mapping-heading">
          <div class="section-heading">
            <div>
              <span class="section-index">02</span>
              <h2 id="mapping-heading">端口映射</h2>
            </div>
            <button id="add-mapping" class="text-button" type="button"><i data-lucide="plus"></i>添加转发</button>
          </div>

          <div class="mapping-list">
            <div class="mapping-labels" aria-hidden="true">
              <span>本地端口</span><span></span><span>远程端口</span><span></span>
            </div>
            ${config.mappings.map((mapping, index) => `
              <div class="mapping-row" data-id="${mapping.id}">
                <label><span class="mobile-label">本地端口</span><input data-field="localPort" type="number" min="1" max="65535" value="${mapping.localPort}" aria-label="第 ${index + 1} 条转发的本地端口" required /></label>
                <span class="route-line"><span></span></span>
                <label><span class="mobile-label">远程端口</span><input data-field="remotePort" type="number" min="1" max="65535" value="${mapping.remotePort}" aria-label="第 ${index + 1} 条转发的远程端口" required /></label>
                <button class="icon-button delete-mapping" type="button" title="删除此转发" aria-label="删除第 ${index + 1} 条转发" ${config.mappings.length === 1 ? "disabled" : ""}><i data-lucide="trash-2"></i></button>
              </div>
            `).join("")}
          </div>
          <p class="mapping-hint">仅监听本机 127.0.0.1，远端目标固定为服务器上的 127.0.0.1。</p>
        </section>

        <footer class="form-footer">
          <div id="submit-status" class="submit-status" role="status">${escapeHtml(submitMessage)}</div>
          <button class="primary-button" type="submit" ${submitting ? "disabled" : ""}><i data-lucide="save"></i>${submitting ? "正在检查" : "测试并保存"}</button>
        </footer>
      </form>
    </main>
  `;

  createIcons({ icons: { Eye, EyeOff, Plus, Save, Trash2 } });
  bindEvents();
}

function bindEvents(): void {
  document.querySelector<HTMLButtonElement>(".password-toggle")?.addEventListener("click", () => {
    syncServerFields();
    passwordVisible = !passwordVisible;
    render();
  });

  document.querySelector<HTMLButtonElement>("#add-mapping")?.addEventListener("click", () => {
    syncServerFields();
    syncMappings();
    config.mappings.push(createDefaultMapping());
    render();
  });

  document.querySelectorAll<HTMLButtonElement>(".delete-mapping").forEach((button) => {
    button.addEventListener("click", () => {
      syncServerFields();
      syncMappings();
      const row = button.closest<HTMLElement>(".mapping-row");
      config.mappings = config.mappings.filter((mapping) => mapping.id !== row?.dataset.id);
      render();
    });
  });

  document.querySelector<HTMLFormElement>("#settings-form")?.addEventListener("submit", async (event) => {
    event.preventDefault();
    syncServerFields();
    syncMappings();
    submitting = true;
    submitMessage = "正在检查本地端口并连接 SSH 服务器...";
    render();
    try {
      await invoke("test_save_and_connect", { config });
      submitMessage = "所有检查均已通过，配置已加密保存并完成重连。";
      submitting = false;
      render();
      await invoke("hide_settings");
    } catch (error) {
      submitting = false;
      submitMessage = String(error);
      render();
    }
  });
}

function syncServerFields(): void {
  const form = document.querySelector<HTMLFormElement>("#settings-form");
  if (!form) return;
  const data = new FormData(form);
  config.host = String(data.get("host") ?? "");
  config.sshPort = Number(data.get("sshPort"));
  config.username = String(data.get("username") ?? "");
  config.password = String(data.get("password") ?? "");
}

function syncMappings(): void {
  document.querySelectorAll<HTMLElement>(".mapping-row").forEach((row) => {
    const mapping = config.mappings.find((item) => item.id === row.dataset.id);
    if (!mapping) return;
    mapping.localPort = Number(row.querySelector<HTMLInputElement>("[data-field='localPort']")?.value);
    mapping.remotePort = Number(row.querySelector<HTMLInputElement>("[data-field='remotePort']")?.value);
  });
}

function escapeAttribute(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

function escapeHtml(value: string): string {
  return escapeAttribute(value).replaceAll("'", "&#39;");
}

function statusLabel(status: ConnectionStatus): string {
  switch (status.kind) {
    case "unconfigured": return "未配置";
    case "connecting": return "正在连接";
    case "connected": return "已连接";
    case "reconnecting": return `重连中：${status.message}`;
    case "error": return `错误：${status.message}`;
  }
}

function requireElement<T extends Element>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) throw new Error(`缺少界面元素：${selector}`);
  return element;
}

async function initialize(): Promise<void> {
  render();
  try {
    config = await invoke<AppConfig>("load_config");
    connectionStatus = await invoke<ConnectionStatus>("current_status");
  } catch (error) {
    submitMessage = `加载配置失败：${String(error)}`;
  }
  await listen<ConnectionStatus>("connection-status", ({ payload }) => {
    syncServerFields();
    syncMappings();
    connectionStatus = payload;
    render();
  });
  await getCurrentWindow().onCloseRequested(async (event) => {
    event.preventDefault();
    await invoke("hide_settings");
  });
}

void initialize();