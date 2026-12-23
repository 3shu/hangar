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

// Igual para una shell local en la carpeta de un repositorio.
export const OPEN_REPO = "hangar:open-repo";

export interface OpenRepoDetail {
  id: number;
  name: string;
}

export function requestRepoTerminal(detail: OpenRepoDetail): void {
  window.dispatchEvent(new CustomEvent<OpenRepoDetail>(OPEN_REPO, { detail }));
}

export const OPEN_LOCAL = "hangar:open-local";

export const requestLocalTerminal = () => window.dispatchEvent(new Event(OPEN_LOCAL));
