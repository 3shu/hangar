import type { Environment } from "../../bindings";

// El panel de servidores pide una pestaña ssh al workspace sin compartir estado de React.
export const OPEN_SSH = "hangar:open-ssh";

export interface OpenSshDetail {
  id: number;
  name: string;
  env: Environment;
}

export function requestSsh(detail: OpenSshDetail): void {
  window.dispatchEvent(new CustomEvent<OpenSshDetail>(OPEN_SSH, { detail }));
}
