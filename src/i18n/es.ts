import type { Messages } from "./en";

export const es: Messages = {
  appVersion: (name, version) => `${name} v${version}`,
  error: (message) => `Error: ${message}`,
  terminalTab: (n) => `Terminal ${n}`,
  newTerminal: "Nueva terminal",
  closeTerminal: "Cerrar terminal",
  terminalExited: "[el proceso terminó]",
};
