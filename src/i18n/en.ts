// Fuente de las claves: es.ts se tipa contra este objeto (ADR-009).
export const en = {
  appVersion: (name: string, version: string) => `${name} v${version}`,
  error: (message: string) => `Error: ${message}`,
  terminalTab: (n: number) => `Terminal ${n}`,
  newTerminal: "New terminal",
  closeTerminal: "Close terminal",
  terminalExited: "[process exited]",
};

export type Messages = typeof en;
