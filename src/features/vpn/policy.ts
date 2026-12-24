import type { VpnStatus_Serialize } from "../../bindings";

/** Nombre visible de un perfil: `mi-vpn-1734000000000` → `mi-vpn`. */
export const profileLabel = (id: string) => id.replace(/-\d+$/, "");

/** Perfil encendido o en camino; `null` si no hay ninguno. */
export const activeProfile = (s: VpnStatus_Serialize) =>
  s.state === "disconnected" || s.state === "error" ? null : s.profile;

export type VpnPolicy =
  | { kind: "none" }
  | { kind: "ok"; required: string }
  | { kind: "pending"; required: string }
  | { kind: "missing"; required: string }
  | { kind: "switch"; required: string; active: string | null };

/** Política de VPN (spec 7.3): solo informa; cambiar requiere un clic del usuario. */
export function vpnPolicy(required: string | null, status: VpnStatus_Serialize, profiles: string[]): VpnPolicy {
  if (!required) return { kind: "none" };
  if (!profiles.includes(required)) return { kind: "missing", required };
  const active = activeProfile(status);
  if (active === required) return status.state === "connected" ? { kind: "ok", required } : { kind: "pending", required };
  return { kind: "switch", required, active };
}
