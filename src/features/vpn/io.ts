import { commands, events } from "../../bindings";

/** Espera a que la VPN quede apagada tras pedir la desconexión (máx. 15 s). */
export function disconnectAndWait(): Promise<void> {
  return new Promise((resolve, reject) => {
    const off = events.vpnStatus.listen(({ payload }) => {
      if (payload.state === "disconnected" || payload.state === "error") done(resolve);
    });
    const timer = setTimeout(() => done(() => reject(new Error("timeout"))), 15000);
    const done = (f: () => void) => {
      clearTimeout(timer);
      off.then((u) => u());
      f();
    };
    // Tras registrar el listener: así no se pierde el evento.
    off.then(() => commands.vpnDisconnect());
  });
}
