import { useState } from "react";
import { useAppStore } from "../store/appStore";
import type { ConflictPolicy } from "../types";
import {
  Badge,
  Button,
  Card,
  Field,
  Input,
  ScreenHeader,
  Select,
  Stat,
  Toggle,
} from "../components/ui";
import { AlertIcon, FolderIcon, SyncIcon } from "../components/Icons";
import { humanBytes } from "../lib/format";

const DEFAULT_FOLDER = "~/Pictures/Fling Sync";

export function SyncScreen() {
  const devices = useAppStore((state) => state.devices);
  const plan = useAppStore((state) => state.syncPlan);
  const busy = useAppStore((state) => state.syncBusy);
  const error = useAppStore((state) => state.syncError);
  const planSync = useAppStore((state) => state.planSync);
  const startSync = useAppStore((state) => state.startSync);
  const pickFolder = useAppStore((state) => state.pickFolder);

  const [peerId, setPeerId] = useState("");
  const [folder, setFolder] = useState(DEFAULT_FOLDER);
  const [policy, setPolicy] = useState<ConflictPolicy>("skip");
  const [metered, setMetered] = useState(false);

  const resolvedPeerId = peerId || devices[0]?.id || "";
  const scan = () =>
    void planSync(resolvedPeerId, folder.trim() || DEFAULT_FOLDER, policy, metered);
  const blocked = plan?.status === "blocked";

  return (
    <div>
      <ScreenHeader
        title="Folder sync"
        subtitle="Push the files that changed to another device. One-way, never deletes."
      />

      <Card className="p-4">
        <Field label="Send to" hint="The folder is compared against this peer's sync folder.">
          <Select
            aria-label="Sync target"
            value={resolvedPeerId}
            onChange={(event) => setPeerId(event.target.value)}
          >
            {devices.length === 0 ? (
              <option value="">No devices nearby</option>
            ) : null}
            {devices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.alias}
              </option>
            ))}
          </Select>
        </Field>

        <Field
          label="Folder to sync"
          hint="Only this folder is read; ignored folders like node_modules and .git are skipped."
        >
          <div className="flex gap-2">
            <Input
              value={folder}
              onChange={(event) => setFolder(event.target.value)}
              placeholder={DEFAULT_FOLDER}
              aria-label="Folder to sync"
            />
            <Button
              variant="secondary"
              className="shrink-0"
              aria-label="Browse for folder"
              onClick={() =>
                void pickFolder().then((picked) => {
                  if (picked) setFolder(picked);
                })
              }
            >
              <FolderIcon size={16} /> Browse
            </Button>
          </div>
        </Field>

        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="When a file exists on the other device">
            <Select
              aria-label="Conflict policy"
              value={policy}
              onChange={(event) => setPolicy(event.target.value as ConflictPolicy)}
            >
              <option value="skip">Skip it (recommended)</option>
              <option value="overwrite">Overwrite the remote copy</option>
              <option value="rename">Send next to it, renamed</option>
            </Select>
          </Field>
          <div className="py-3">
            <Toggle
              label="Treat this network as metered"
              description="Blocks the plan unless metered sync is allowed in Settings."
              checked={metered}
              onChange={setMetered}
            />
          </div>
        </div>

        <Button
          className="mt-2 w-full"
          loading={busy}
          disabled={resolvedPeerId === ""}
          onClick={scan}
        >
          <FolderIcon size={17} /> {plan ? "Scan again" : "Scan folder"}
        </Button>
      </Card>

      {error ? (
        <div
          role="alert"
          className="mt-4 flex items-start gap-2 rounded-2xl border border-danger/30 bg-danger/10 px-3.5 py-3 text-sm text-danger"
        >
          <AlertIcon size={17} className="mt-0.5 shrink-0" />
          <p>{error}</p>
        </div>
      ) : null}

      {plan ? (
        <div className="mt-4 space-y-3">
          <Card className="p-4">
            <div className="flex items-center justify-between gap-3">
              <div className="flex min-w-0 items-center gap-2">
                <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary">
                  <SyncIcon size={18} />
                </span>
                <div className="min-w-0">
                  <p className="truncate text-sm font-semibold">{plan.folder}</p>
                  <p className="text-[11px] text-muted">
                    {plan.filesToSend + plan.unchanged} files scanned
                  </p>
                </div>
              </div>
              <Badge
                tone={
                  plan.status === "blocked"
                    ? "warning"
                    : plan.status === "up-to-date"
                      ? "success"
                      : "primary"
                }
              >
                {plan.status === "blocked"
                  ? "Blocked"
                  : plan.status === "up-to-date"
                    ? "Up to date"
                    : "Ready"}
              </Badge>
            </div>

            <div className="mt-4 grid grid-cols-3 gap-2.5">
              <Stat label="To send" value={String(plan.filesToSend)} />
              <Stat label="Size" value={humanBytes(plan.bytesToSend)} />
              <Stat label="Unchanged" value={String(plan.unchanged)} />
            </div>

            {plan.conflicts > 0 ? (
              <p className="mt-3 rounded-xl bg-warning/10 px-3 py-2 text-[11px] text-warning">
                {plan.conflicts} conflict{plan.conflicts === 1 ? "" : "s"} will be
                skipped with the current policy.
              </p>
            ) : null}

            {plan.blockedReason ? (
              <p className="mt-3 rounded-xl bg-warning/10 px-3 py-2 text-[11px] leading-relaxed text-warning">
                {plan.blockedReason}
              </p>
            ) : null}

            <Button
              className="mt-4 w-full"
              size="lg"
              disabled={blocked || plan.filesToSend === 0 || resolvedPeerId === ""}
              loading={busy}
              onClick={() =>
                void startSync(resolvedPeerId, plan.folder, policy, metered)
              }
            >
              <SyncIcon size={18} />
              {blocked
                ? "Blocked by metered policy"
                : plan.filesToSend === 0
                  ? "Everything is up to date"
                  : `Sync ${plan.filesToSend} file${plan.filesToSend === 1 ? "" : "s"}`}
            </Button>
          </Card>

          <p className="px-1 text-[11px] leading-relaxed text-muted">
            Sync copies changed files to the other device. It never deletes remote
            files and never propagates deletions, so a mistake cannot wipe a folder.
          </p>
        </div>
      ) : (
        <Card className="mt-4 flex items-start gap-3 p-4 text-sm text-muted">
          <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-surface-2 text-primary">
            <SyncIcon size={18} />
          </span>
          <p className="leading-relaxed">
            Choose a folder and scan to preview exactly what would be sent. Nothing is
            transferred until you confirm.
          </p>
        </Card>
      )}
    </div>
  );
}
