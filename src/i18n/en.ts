import type { VpnState } from "../bindings";

// Fuente de las claves: es.ts se tipa contra este objeto (ADR-009).
export const en = {
  appVersion: (name: string, version: string) => `${name} v${version}`,
  error: (message: string) => `Error: ${message}`,
  terminalTab: (n: number) => `Terminal ${n}`,
  newTerminal: "New terminal",
  closeTerminal: "Close terminal",
  terminalExited: "[process exited]",
  vpnState: {
    disconnected: "VPN off",
    connecting: "Connecting…",
    connected: "VPN on",
    reconnecting: "Reconnecting…",
    error: "VPN error",
  } as Record<VpnState, string>,
  vpnProfile: "VPN profile",
  vpnNoProfiles: "No profiles",
  vpnUser: "User",
  vpnPassword: "Password",
  vpnConnect: "Connect",
  vpnDisconnect: "Disconnect",
  vpnImport: "Import",
  vpnImportPlaceholder: "Path to .ovpn (or drop it here)",
  vpnImported: "Profile imported",
  vpnCredentialsFile: (p: string) => `Its credentials file (${p}) was not copied.`,
  vpnSaveKeychain: "Save to Keychain",
  vpnCredentialsSaved: (p: string) =>
    `Credentials saved to Keychain. You can delete ${p} yourself if nothing else uses it.`,
  vpnDelete: "Delete imported profile",
  vpnDeleteConfirm: "Delete copy and its credentials",
  vpnScripts: (d: string) => `This profile runs programs (${d}). They will not run.`,
  vpnImportAnyway: "Import anyway",
  cancel: "Cancel",
  vpnOtp: "Code",
  vpnRemember: "Remember",
  vpnRememberHint: "Save user and password to Keychain. Next time you only press Connect; the code is never saved.",
  vpnSaved: "Saved credentials",
  vpnForget: "Forget",
  vpnForgetHint: "Delete the saved user and password from Keychain.",
};

export type Messages = typeof en;
