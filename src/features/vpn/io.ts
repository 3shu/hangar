import { commands, events } from "../../bindings";
import type { VpnIo } from "./switch";

/** Espera a que la VPN quede apagada tras pedir la desconexión (máx. 15 s). */
function disconnectAndWait(): Promise<void> {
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

export const vpnIo: VpnIo = {
  disconnectAndWait,
  // Sin contraseña, Rust usa la de Keychain. El código nunca se guarda.
  connect: async (id, { user, password, otp, remember }) => {
    await commands.vpnConnect(id, user || null, password || null, otp || null, remember && !!password);
  },
};
