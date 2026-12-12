import { ProviderStatusPanel } from "@/components/analysis/provider-status-panel";
import { ProviderBillingPanel } from "@/components/settings/provider-billing-panel";

export const metadata = { title: "Settings" };

export default function SettingsPage() {
  return (
    <div className="mx-auto max-w-5xl space-y-6">
      <h1 className="page-title">Settings</h1>
      <ProviderStatusPanel />
      <ProviderBillingPanel />
    </div>
  );
}
