import { useCallback, useEffect, useRef, useState } from "react";
import { commands, events, type AppError, type TunnelKind, type TunnelState, type TunnelView_Serialize } from "../../bindings";
import { t } from "../../i18n";
import { describeTunnel, emptyTunnel, fromTunnel, toInput, withLatest, type TunnelForm } from "./form";

const KINDS: TunnelKind[] = ["local", "remote", "dynamic"];

const message = (e: unknown) => (e as Partial<AppError>)?.message ?? String(e);

function stateText(s: TunnelState): string {
  switch (s.kind) {
    case "retrying":
      return `${t.tunnelState.retrying(s.attempt)}${s.error ? `: ${s.error}` : ""}`;
    case "failed":
      return `${t.tunnelState.failed}: ${s.error}`;
    default:
      return t.tunnelState[s.kind];
  }
}

/** Túneles del servidor seleccionado (spec 7.4). */
export function TunnelSection({ serverId }: { serverId: number }) {
  const [tunnels, setTunnels] = useState<TunnelView_Serialize[]>([]);
  // `id: null` = alta nueva.
  const [editing, setEditing] = useState<{ id: number | null; form: TunnelForm } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Último estado por evento: gana a una lista que llegue más tarde con una foto vieja.
  const latest = useRef(new Map<number, TunnelState>());

  const refresh = useCallback(async () => {
    try {
      const list = (await commands.tunnelList()).filter((x) => x.serverId === serverId);
      setTunnels(withLatest(list, latest.current));
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  }, [serverId]);

  useEffect(() => {
    setEditing(null);
    setNotice(null);
    refresh();
  }, [refresh]);

  useEffect(() => {
    const off = events.tunnelStatus.listen(({ payload }) => {
      latest.current.set(payload.id, payload.state);
      setTunnels((ts) => withLatest(ts, latest.current));
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  const run = async (action: () => Promise<unknown>) => {
    setNotice(null);
    try {
      await action();
      await refresh();
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const save = () => {
    if (!editing) return;
    const input = toInput(serverId, editing.form);
    if (!input) return setNotice(t.tunnelBadPort);
    run(async () => {
      if (editing.id === null) await commands.tunnelCreate(input);
      else await commands.tunnelUpdate(editing.id, input);
      setEditing(null);
    });
  };

  const set = (patch: Partial<TunnelForm>) => setEditing((e) => e && { ...e, form: { ...e.form, ...patch } });
  const f = editing?.form;

  return (
    <section className="tunnels">
      <header>
        <span>{t.tunnels}</span>
        <button onClick={() => setEditing({ id: null, form: emptyTunnel })} title={t.tunnelAdd} aria-label={t.tunnelAdd}>
          +
        </button>
      </header>
      <ul>
        {tunnels.length === 0 && <li className="empty">{t.tunnelNone}</li>}
        {tunnels.map((x) => {
          const idle = x.state.kind === "stopped" || x.state.kind === "failed";
          return (
            <li key={x.id}>
              <div className="tunnel-head">
                <span className={`tunnel-dot ${x.state.kind}`} role="img" aria-label={stateText(x.state)} title={stateText(x.state)} />
                <span className="tunnel-name">{x.name}</span>
              </div>
              <small>{describeTunnel(x, t.tunnelRemote)}</small>
              {x.state.kind !== "stopped" && x.state.kind !== "active" && (
                <small className={`tunnel-state ${x.state.kind}`}>{stateText(x.state)}</small>
              )}
              <div className="row">
                {idle && <button onClick={() => run(() => commands.tunnelStart(x.id))}>{t.tunnelStart}</button>}
                {x.state.kind !== "stopped" && (
                  <button onClick={() => run(() => commands.tunnelStop(x.id))}>{t.tunnelStop}</button>
                )}
                <button disabled={!idle} onClick={() => setEditing({ id: x.id, form: fromTunnel(x) })}>
                  {t.tunnelEdit}
                </button>
                <button disabled={!idle} onClick={() => run(() => commands.tunnelDelete(x.id))}>
                  {t.tunnelDelete}
                </button>
              </div>
            </li>
          );
        })}
      </ul>

      {f && (
        <form
          className="server-form"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <label>
            {t.tunnelName}
            <input value={f.name} onChange={(e) => set({ name: e.target.value })} required maxLength={64} />
          </label>
          <label>
            {t.tunnelKindLabel}
            <select value={f.kind} onChange={(e) => set({ kind: e.target.value as TunnelKind })}>
              {KINDS.map((k) => (
                <option key={k} value={k}>
                  {t.tunnelKind[k]}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t.tunnelListenPort}
            <input
              value={f.listenPort}
              onChange={(e) => set({ listenPort: e.target.value })}
              placeholder="15432"
              inputMode="numeric"
              required
            />
          </label>
          {f.kind !== "dynamic" && (
            <div className="row">
              <label>
                {t.tunnelTargetHost}
                <input value={f.targetHost} onChange={(e) => set({ targetHost: e.target.value })} placeholder="localhost" required />
              </label>
              <label className="port">
                {t.tunnelTargetPort}
                <input
                  value={f.targetPort}
                  onChange={(e) => set({ targetPort: e.target.value })}
                  placeholder="5432"
                  inputMode="numeric"
                  required
                />
              </label>
            </div>
          )}
          <div className="row">
            <button type="submit">{t.save}</button>
            <button type="button" onClick={() => setEditing(null)}>
              {t.cancel}
            </button>
          </div>
        </form>
      )}
      {notice && <p className="notice">{notice}</p>}
    </section>
  );
}
