export interface Credentials {
  user: string;
  password: string;
  otp: string;
  remember: boolean;
}

/** Lo que `switchVpn` necesita de fuera; `io.ts` lo implementa con los comandos reales. */
export interface VpnIo {
  disconnectAndWait(): Promise<void>;
  connect(id: string, c: Credentials): Promise<void>;
}

/**
 * Conecta `required`, apagando antes la activa: solo puede haber una (spec 7.3).
 * Si la activa no termina de apagarse, o se cancela entretanto, no intenta conectar.
 */
export async function switchVpn(
  required: string,
  active: string | null,
  c: Credentials,
  io: VpnIo,
  signal?: AbortSignal,
): Promise<void> {
  if (active) await io.disconnectAndWait();
  if (signal?.aborted) return;
  await io.connect(required, c);
}
