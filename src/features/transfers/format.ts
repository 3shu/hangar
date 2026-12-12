import type { TransferInput } from "../../bindings";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** Bytes en base 1024 con un decimal desde KB: `1.5 MB`. */
export function formatBytes(n: number): string {
  let i = 0;
  while (n >= 1024 && i < UNITS.length - 1) {
    n /= 1024;
    i++;
  }
  return i === 0 ? `${n} B` : `${n.toFixed(1)} ${UNITS[i]}`;
}

/** `local → remoto` o `remoto → local`, en el sentido de la copia. */
export function describeTransfer(x: TransferInput): string {
  const remote = `:${x.remotePath}`;
  return x.direction === "upload" ? `${x.localPath} → ${remote}` : `${remote} → ${x.localPath}`;
}
