export interface PortMapping {
  id: string;
  localPort: number;
  remotePort: number;
}

export interface AppConfig {
  host: string;
  sshPort: number;
  username: string;
  password: string;
  mappings: PortMapping[];
}

export type ConnectionStatus =
  | { kind: "unconfigured" }
  | { kind: "connecting" }
  | { kind: "connected" }
  | { kind: "reconnecting"; message: string }
  | { kind: "error"; message: string };

export const createDefaultMapping = (): PortMapping => ({
  id: crypto.randomUUID(),
  localPort: 5173,
  remotePort: 5173,
});

export const createDefaultConfig = (): AppConfig => ({
  host: "",
  sshPort: 22,
  username: "root",
  password: "",
  mappings: [createDefaultMapping()],
});