import { useEffect, useRef, useState } from "react";
import { commands } from "../../bindings";
import { describeMsg, errorText, t } from "../../i18n";
import { Status } from "../shell/icons";
import { activeProfile, profileLabel } from "./policy";
import type { VpnData } from "./useVpn";

interface Props {
  vpn: VpnData;
  /** Perfil que exige el servidor; sin él, se elige aquí. */
  fixed: string | null;
  /** Servidores que usan ahora la VPN activa. */
  affected: string[];
  onDone?: () => void;
  onCancel?: () => void;
}

/**
 * Conectar una VPN o cambiar de una a otra. `vpnConnect` vuelve al lanzar openvpn: un
 * código rechazado llega después como estado, así que el formulario sigue aquí hasta conectar.
 */
export function VpnForm({ vpn, fixed, affected, onDone, onCancel }: Props) {
  const { status, profiles } = vpn;
  const [picked, setPicked] = useState(profiles[0] ?? "");
  const profile = fixed ?? picked;
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const [otp, setOtp] = useState("");
  const [remember, setRemember] = useState(false);
  // Atado al perfil: la respuesta de A no debe aplicarse a B. `null` = aún sin saber.
  const [savedOf, setSavedOf] = useState<{ profile: string; saved: boolean } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const submitted = useRef(false);

  const running = activeProfile(status);
  const active = running === profile ? null : running;
  const connecting = running === profile && status.state !== "connected";
  const saved = savedOf?.profile === profile ? savedOf.saved : null;

  // Se repite al fallar: con "Recordar", las credenciales ya están en Keychain.
  useEffect(() => {
    let live = true;
    commands
      .vpnHasCredentials(profile)
      .catch(() => false)
      .then((x) => {
        if (live) setSavedOf({ profile, saved: x });
      });
    return () => {
      live = false;
    };
  }, [profile, status.state]);

  useEffect(() => {
    if (submitted.current && status.state === "connected" && status.profile === profile) onDone?.();
  }, [status, profile, onDone]);

  const submit = async () => {
    submitted.current = true;
    setError(null);
    const c = { user, password, otp, remember };
    // Contraseña y código no se conservan en la interfaz, vaya bien o mal.
    setPassword("");
    setOtp("");
    await vpn.connect(profile, c);
  };

  const forget = async () => {
    try {
      await commands.vpnForgetCredentials(profile);
      setSavedOf({ profile, saved: false });
    } catch (e) {
      setError(t.error(errorText(e)));
    }
  };

  const failed =
    error ??
    (vpn.failure?.profile === profile ? vpn.failure.text : null) ??
    (status.state === "error" && status.profile === profile && status.detail ? describeMsg(status.detail) : null);
  const locked = vpn.switching || connecting;

  return (
    <form
      className="form"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      {active && (
        <p className="hint">
          {t.vpnOnlyOne} {affected.length > 0 && t.vpnAffected(profileLabel(active), affected.join(", "))}
        </p>
      )}
      {fixed === null && (
        <label>
          {t.vpnProfile}
          <select
            value={picked}
            disabled={locked}
            onChange={(e) => {
              setPicked(e.target.value);
              // Lo escrito era para el perfil anterior.
              setPassword("");
              setOtp("");
              setError(null);
            }}
          >
            {profiles.map((p) => (
              <option key={p} value={p}>
                {profileLabel(p)}
              </option>
            ))}
          </select>
        </label>
      )}
      {saved === false && (
        <div className="row">
          <label>
            {t.vpnUser}
            <input value={user} disabled={locked} onChange={(e) => setUser(e.target.value)} autoComplete="off" />
          </label>
          <label>
            {t.vpnPassword}
            <input
              type="password"
              value={password}
              disabled={locked}
              onChange={(e) => setPassword(e.target.value)}
              autoComplete="off"
            />
          </label>
        </div>
      )}
      {saved && (
        <div className="actions">
          <span className="hint">{t.vpnSaved}</span>
          <button type="button" className="btn small" disabled={locked} title={t.vpnForgetHint} onClick={forget}>
            {t.vpnForget}
          </button>
        </div>
      )}
      <label className="w-otp">
        {t.vpnOtp}
        <input
          value={otp}
          disabled={locked}
          onChange={(e) => setOtp(e.target.value)}
          autoComplete="one-time-code"
          inputMode="numeric"
        />
      </label>
      {saved === false && (
        <label className="inline" title={t.vpnRememberHint}>
          <input
            type="checkbox"
            checked={remember}
            disabled={locked}
            onChange={(e) => setRemember(e.target.checked)}
          />
          {t.vpnRemember}
        </label>
      )}
      {locked ? (
        <p role="status" className="state">
          <Status tone="busy" />
          {status.detail && connecting ? `${t.vpnState.connecting} · ${describeMsg(status.detail)}` : t.vpnState.connecting}
        </p>
      ) : (
        failed && (
          <p role="alert" className="error">
            {failed}
          </p>
        )
      )}
      <div className="actions">
        <span className="spacer" />
        {onCancel && (
          <button type="button" className="btn" onClick={onCancel}>
            {/* Ya lanzada, cerrar no la detiene: para eso está "Desconectar". */}
            {connecting ? t.close : t.cancel}
          </button>
        )}
        <button type="submit" className="btn primary" disabled={locked || !profile || saved === null}>
          {active ? t.vpnSwitchButton(profileLabel(active)) : t.vpnConnect}
        </button>
      </div>
    </form>
  );
}
