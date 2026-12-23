import type { Environment } from "../../bindings";
import { t } from "../../i18n";

export function EnvBadge({ env }: { env: Environment }) {
  return <span className={`env-badge ${env}`}>{t.serverEnv[env]}</span>;
}
