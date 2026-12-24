import { useState } from "react";
import { commands, type EffectiveConfig_Serialize, type Key, type Server_Serialize } from "../../bindings";
import { errorText, t } from "../../i18n";

/** Cómo se conecta el servidor. Se monta con `key={server.id}`: nada pasa de uno a otro. */
export function ConnectionPane({ server, keys }: { server: Server_Serialize; keys: Key[] }) {
  const [effective, setEffective] = useState<EffectiveConfig_Serialize | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const show = async () => {
    try {
      setEffective(await commands.serverEffectiveConfig(server.id));
      setNotice(null);
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  const tg = server.target;
  const facts: [string, string][] =
    tg.kind === "alias"
      ? [[t.serverAlias, tg.alias]]
      : [
          [t.serverHost, tg.host],
          [t.serverUser, tg.user ?? "—"],
          [t.serverPort, String(tg.port ?? 22)],
        ];
  facts.push([t.serverKey, keys.find((k) => k.id === server.keyId)?.name ?? t.serverKeyNone]);

  return (
    <>
      <div className="pane-head">
        <h2>{t.connection}</h2>
        <button type="button" className="btn small" onClick={show}>
          {t.serverEffective}
        </button>
      </div>
      <dl className="facts">
        {facts.map(([k, v]) => (
          <div key={k}>
            <dt>{k}</dt>
            <dd>{v}</dd>
          </div>
        ))}
      </dl>
      {effective && (
        <>
          <h3>{t.serverEffective}</h3>
          <dl className="facts mono">
            {(
              [
                ["HostName", effective.hostname],
                ["User", effective.user],
                ["Port", effective.port],
                ["ProxyJump", effective.proxyJump],
                ["IdentityFile", effective.identityFiles.join("\n")],
              ] as const
            )
              .filter(([, v]) => v)
              .map(([k, v]) => (
                <div key={k}>
                  <dt>{k}</dt>
                  <dd>{v}</dd>
                </div>
              ))}
          </dl>
        </>
      )}
      {notice && (
        <p role="alert" className="error">
          {notice}
        </p>
      )}
    </>
  );
}
