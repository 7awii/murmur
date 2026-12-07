/**
 * SOURCE OF TRUTH KEYWORDS: useUpdate, UpdateStatus, checkForUpdate,
 *   installUpdate, updateAvailable, update-state
 * WHAT:  The update state the dashboard shows — checking, up to date,
 *        available (with its version), checks off, or unreachable — and the
 *        install action.
 * WHY:   Two places show it: the bar along the bottom of the dashboard and the
 *        About row in Settings. They used to be one component, and a second
 *        copy of "ask once on mount, then listen for the event, then install
 *        and surface a failure" is how the two would come to disagree. Same
 *        shape as before: a command for the answer that already exists, the
 *        event for a check that lands while the window is open.
 * WHERE: UpdateNotice.tsx and settings/_components/AboutRow.tsx.
 */

import { useCallback, useEffect, useState } from "react";
import { commands, events, type AppError } from "@/lib/bindings";
import { unwrapCommand } from "@/lib/ipc";
import { useTauriEvent } from "@/lib/use-event";

export type UpdateStatus = "CHECKING" | "UP_TO_DATE" | "AVAILABLE" | "DISABLED" | "UNREACHABLE";

export interface UpdateState {
  status: UpdateStatus;
  /** The newer version, when status is AVAILABLE. */
  available: string | null;
  installing: boolean;
  installError: AppError | null;
  install: () => void;
}

export function useUpdate(): UpdateState {
  const [status, setStatus] = useState<UpdateStatus>("CHECKING");
  const [available, setAvailable] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [installError, setInstallError] = useState<AppError | null>(null);

  // The answer that may already exist from the launch check.
  useEffect(() => {
    void unwrapCommand(commands.checkForUpdate).then((result) => {
      if (result.status === "error") return setStatus("UNREACHABLE");
      if (result.data.kind === "AVAILABLE") setAvailable(result.data.version);
      setStatus(result.data.kind);
    });
  }, []);

  // And a check that lands while the window happens to be open.
  useTauriEvent(events.updateAvailable, (payload) => {
    setAvailable(payload.version);
    setStatus("AVAILABLE");
  });

  const install = useCallback(() => {
    setInstalling(true);
    setInstallError(null);
    void unwrapCommand(commands.installUpdate).then((result) => {
      // On success the app is replaced and restarts, so there is no success
      // state to render — only the failure needs somewhere to go.
      if (result.status === "error") {
        setInstallError(result.error);
        setInstalling(false);
      }
    });
  }, []);

  return { status, available, installing, installError, install };
}
