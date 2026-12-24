import { t } from "../../i18n";
import { RetentionSetting } from "../activity/RetentionSetting";
import { ConfigSection } from "../config/ConfigSection";
import { ShortcutSetting } from "../launcher/ShortcutSetting";
import type { VpnData } from "../vpn/useVpn";
import { VpnProfiles, type Drop } from "../vpn/VpnProfiles";

interface Props {
  vpn: VpnData;
  pendingDrop: Drop | null;
  onDropHandled: () => void;
}

export function SettingsView({ vpn, pendingDrop, onDropHandled }: Props) {
  return (
    <section className="section" aria-label={t.settings}>
      <header className="section-head">
        <h1>{t.settings}</h1>
      </header>
      <div className="settings">
        <VpnProfiles vpn={vpn} pendingDrop={pendingDrop} onDropHandled={onDropHandled} />
        <ShortcutSetting />
        <RetentionSetting />
        <ConfigSection />
      </div>
    </section>
  );
}
