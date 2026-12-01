import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import { useAppStore } from "../store/appStore";
import type { MeteredPolicy, Settings, ThemeMode } from "../types";
import {
  Badge,
  Button,
  Card,
  Field,
  Input,
  ScreenHeader,
  Segmented,
  Select,
  Toggle,
} from "../components/ui";
import { shortFingerprint } from "../lib/format";
import { CheckIcon, TrashIcon } from "../components/Icons";

export function SettingsScreen() {
  const settings = useAppStore((state) => state.settings);
  const saveSettings = useAppStore((state) => state.saveSettings);
  const simulateIncoming = useAppStore((state) => state.simulateIncoming);
  const navigate = useAppStore((state) => state.navigate);
  const diagnostics = useAppStore((state) => state.diagnostics);
  const loadDiagnostics = useAppStore((state) => state.loadDiagnostics);
  const [draft, setDraft] = useState<Settings | null>(settings);
  const [saving, setSaving] = useState(false);
  const [touched, setTouched] = useState(false);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  if (!draft) return null;

  const aliasError =
    draft.alias.trim().length < 1 || draft.alias.trim().length > 32
      ? "Device name must be 1–32 characters."
      : "";
  const limitError =
    draft.historyLimit < 1 || draft.historyLimit > 10_000
      ? "Use a value between 1 and 10,000."
      : "";
  const dirty = JSON.stringify(draft) !== JSON.stringify(settings);

  function update<K extends keyof Settings>(key: K, value: Settings[K]): void {
    setTouched(true);
    setDraft((current) => (current ? { ...current, [key]: value } : current));
  }

  async function save(): Promise<void> {
    if (!draft || aliasError || limitError) return;
    setSaving(true);
    const ok = await saveSettings(draft);
    setSaving(false);
    if (ok) {
      setTouched(false);
      navigate("home");
    }
  }

  return (
    <div>
      <ScreenHeader
        title="Settings"
        subtitle="Stored on this device only. No account, nothing uploaded."
      />

      <div className="space-y-4">
        <Section title="Device">
          <Field label="Device name" error={aliasError || undefined}>
            <Input
              value={draft.alias}
              maxLength={32}
              onChange={(event) => update("alias", event.target.value)}
              aria-label="Device name"
            />
          </Field>
          <div className="flex items-center justify-between gap-3 py-3">
            <div>
              <p className="text-sm font-medium">Appearance</p>
              <p className="text-xs text-muted">Follow the system or pick one.</p>
            </div>
            <Segmented
              label="Theme"
              value={draft.theme}
              onChange={(theme: ThemeMode) => update("theme", theme)}
              options={[
                { value: "system", label: "Auto" },
                { value: "light", label: "Light" },
                { value: "dark", label: "Dark" },
              ]}
            />
          </div>
        </Section>

        <Section title="Transfers">
          <Toggle
            label="Auto-accept from trusted devices"
            description="Devices you have trusted skip the accept prompt. Everyone else still asks."
            checked={draft.autoAccept}
            onChange={(value) => update("autoAccept", value)}
          />
          <Field
            label="Download folder"
            hint="Empty uses the platform default. Received files are saved here."
          >
            <Input
              value={draft.downloadDir}
              placeholder="~/Downloads/Fling"
              onChange={(event) => update("downloadDir", event.target.value)}
              aria-label="Download folder"
            />
          </Field>
          <Toggle
            label="Show saved photos in the gallery"
            description="Android only: notify the media scanner after receiving an image or video."
            checked={draft.saveToGallery}
            onChange={(value) => update("saveToGallery", value)}
          />
          <Toggle
            label="Keep the screen awake while receiving"
            description="Useful for large transfers; increases battery use."
            checked={draft.keepScreenAwake}
            onChange={(value) => update("keepScreenAwake", value)}
          />
        </Section>

        <Section title="History">
          <Toggle
            label="Remember transfer history"
            description="Filename, device name, size and time. Never file contents or paths."
            checked={draft.historyEnabled}
            onChange={(value) => update("historyEnabled", value)}
          />
          <Field label="Keep at most" error={limitError || undefined}>
            <Input
              type="number"
              min={1}
              max={10_000}
              value={draft.historyLimit}
              disabled={!draft.historyEnabled}
              onChange={(event) =>
                update("historyLimit", Number(event.target.value) || 1)
              }
              aria-label="History limit"
            />
          </Field>
        </Section>

        <Section title="Folder sync">
          <Toggle
            label="Allow folder sync"
            description="Adds the sync screen. Files are only sent when you confirm a scan."
            checked={draft.syncEnabled}
            onChange={(value) => update("syncEnabled", value)}
          />
          <Field label="On metered networks">
            <Select
              value={draft.meteredPolicy}
              onChange={(event) =>
                update("meteredPolicy", event.target.value as MeteredPolicy)
              }
              aria-label="Metered network policy"
            >
              <option value="never">Never sync</option>
              <option value="ask">Ask me each time</option>
              <option value="always">Always allow</option>
            </Select>
          </Field>
        </Section>

        <Section title="Trusted devices">
          {draft.trustedDevices.length === 0 ? (
            <p className="py-2 text-sm text-muted">
              No devices are trusted yet. Trust a device after its first transfer.
            </p>
          ) : (
            <ul className="divide-y divide-line/60">
              {draft.trustedDevices.map((fingerprint) => (
                <li
                  key={fingerprint}
                  className="flex items-center gap-3 py-3"
                >
                  <CheckIcon size={16} className="shrink-0 text-success" />
                  <div className="min-w-0 flex-1">
                    <p className="font-mono text-xs text-text">
                      {shortFingerprint(fingerprint)}
                    </p>
                    <p className="text-[11px] text-muted">Certificate fingerprint</p>
                  </div>
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label="Remove trusted device"
                    onClick={() =>
                      update(
                        "trustedDevices",
                        draft.trustedDevices.filter((f) => f !== fingerprint),
                      )
                    }
                  >
                    <TrashIcon size={14} />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </Section>

        {import.meta.env.DEV ? (
          <Section title="Developer preview">
            <div className="flex items-center justify-between gap-3 py-2">
              <p className="text-xs leading-relaxed text-muted">
                The UI is running against the mock bridge. Trigger an incoming
                request to preview the approval flow.
              </p>
              <Button
                variant="secondary"
                size="sm"
                className="shrink-0"
                onClick={simulateIncoming}
              >
                Simulate
              </Button>
            </div>
          </Section>
        ) : null}

        <Section title="Debug">
          <div className="flex items-center justify-between gap-3 py-2">
            <p className="text-xs leading-relaxed text-muted">
              Device discovery state: sockets, interfaces, packets received.
            </p>
            <Button
              variant="secondary"
              size="sm"
              className="shrink-0"
              onClick={() => void loadDiagnostics()}
            >
              Check
            </Button>
          </div>
          {diagnostics ? (
            <dl className="space-y-1 py-2 text-[11px] leading-relaxed text-muted">
              <DebugRow label="Available" value={diagnostics.available ? "yes" : "no"} />
              {diagnostics.error ? (
                <DebugRow label="Error" value={diagnostics.error} />
              ) : null}
              <DebugRow label="Bound" value={diagnostics.bound ?? "—"} />
              <DebugRow
                label="Multicast"
                value={
                  diagnostics.joinedMulticast === undefined
                    ? "—"
                    : diagnostics.joinedMulticast
                      ? "joined 224.0.0.167"
                      : "not joined (broadcast only)"
                }
              />
              <DebugRow
                label="Interfaces"
                value={diagnostics.interfaces?.join(", ") || "—"}
              />
              <DebugRow
                label="Broadcast"
                value={diagnostics.broadcastTargets?.join(", ") || "—"}
              />
              <DebugRow
                label="Packets"
                value={`${diagnostics.packetsReceived ?? 0} received · ${diagnostics.packetsSent ?? 0} sent`}
              />
              {diagnostics.lastError ? (
                <DebugRow label="Last error" value={diagnostics.lastError} />
              ) : null}
            </dl>
          ) : null}
        </Section>

        <Section title="About">
          <div className="flex items-center justify-between py-2 text-sm">
            <span className="text-muted">Version</span>
            <Badge tone="neutral">0.1.0 · Stage 5</Badge>
          </div>
          <p className="py-2 text-xs leading-relaxed text-muted">
            Fling transfers files directly between devices. No telemetry, ads,
            analytics or cloud. Open source under MIT.
          </p>
        </Section>
      </div>

      <div className="sticky bottom-20 z-20 mt-5 lg:bottom-4">
        <Button
          className="w-full shadow-xl"
          size="lg"
          loading={saving}
          disabled={!dirty || Boolean(aliasError) || Boolean(limitError)}
          onClick={() => void save()}
        >
          {dirty || touched ? "Save settings" : "Saved"}
        </Button>
      </div>
    </div>
  );
}

function DebugRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex gap-2">
      <dt className="w-24 shrink-0 text-muted/70">{label}</dt>
      <dd className="min-w-0 flex-1 break-words">{value}</dd>
    </div>
  );
}

function Section({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <Card className="px-4 py-3">
      <h2 className="mb-1 text-xs font-semibold tracking-[0.14em] text-muted uppercase">
        {title}
      </h2>
      {children}
    </Card>
  );
}
