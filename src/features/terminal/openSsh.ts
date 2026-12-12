// El panel de servidores pide una pestaña ssh al workspace sin compartir estado de React.
export const OPEN_SSH = "hangar:open-ssh";

export interface OpenSshDetail {
  id: number;
  name: string;
}

export function requestSsh(id: number, name: string): void {
  window.dispatchEvent(new CustomEvent<OpenSshDetail>(OPEN_SSH, { detail: { id, name } }));
}
