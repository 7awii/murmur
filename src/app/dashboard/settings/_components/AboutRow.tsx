/**
 * SOURCE OF TRUTH KEYWORDS: AboutRow, getAppVersion, app_version, UpdateStatus,
 *   about-version, InstallUpdateButton
 * WHAT:  A quiet row at the end of General: "Murmur 0.2.1" and whether a newer
 *        version exists, with the same Install button as the update bar.
 * WHY:   Nobody could tell which build they were running. The version comes
 *        from Rust (updates::app_version, from tauri.conf.json) and is never
 *        written here, so it cannot disagree with the updater. It is fetched
 *        separately from the update check because that check is off, offline
 *        or failing in exactly the cases where knowing the version matters.
 * WHERE: SettingsView, as the General section's panel.
 */

import { commands } from "@/lib/bindings";
import { useCommand } from "@/lib/ipc";
import { InstallUpdateButton } from "../../_components/UpdateNotice";
import { useUpdate, type UpdateState, type UpdateStatus } from "../../_components/use-update";

const STATUS_LABEL: Readonly<Record<Exclude<UpdateStatus, "AVAILABLE">, string>> = {
  CHECKING: "Checking for updates…",
  UP_TO_DATE: "Up to date",
  DISABLED: "Update checks are off",
  UNREACHABLE: "Could not check for updates",
};

function caption(update: UpdateState): string {
  if (update.installError) return update.installError.message;
  if (update.status === "AVAILABLE") return `Murmur ${update.available ?? ""} is available`;
  return STATUS_LABEL[update.status];
}

export function AboutRow() {
  const version = useCommand(commands.getAppVersion, []);
  const update = useUpdate();

  return (
    <div className="flex items-center gap-4 py-3">
      <div className="min-w-0 flex-1">
        <p className="text-body text-text-primary tabular-nums">
          {version.data ? `Murmur ${version.data}` : "Murmur"}
        </p>
        <p className="text-caption text-text-secondary">{caption(update)}</p>
      </div>
      {update.status === "AVAILABLE" ? <InstallUpdateButton update={update} /> : null}
    </div>
  );
}
