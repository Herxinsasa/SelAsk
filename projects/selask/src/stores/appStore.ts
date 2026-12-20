/**
 * @brief Shared application mirror store holding Rust-owned config, pets, pet status, and history.
 */

import { create } from "zustand";
import type {
  ApiProfileView,
  AppConfigView,
  BootstrapPayload,
  ConfigUpdatedEvent,
  HistoryEntry,
  PetState,
  PetSummary,
} from "@/types/contract";
import { applyTheme } from "@/utils/theme";

const MAX_HISTORY_ITEMS = 500;

export interface AppStoreState {
  ready: boolean;
  config: AppConfigView | null;
  pets: PetSummary[];
  petState: PetState;
  history: HistoryEntry[];
  historyLoading: boolean;
  setBootstrap: (payload: BootstrapPayload) => void;
  applyConfigUpdated: (payload: ConfigUpdatedEvent) => void;
  setConfigView: (config: AppConfigView) => void;
  setPetState: (petState: PetState) => void;
  setHistory: (entries: HistoryEntry[]) => void;
  prependHistory: (entry: HistoryEntry) => void;
  setHistoryLoading: (loading: boolean) => void;
}

/** @brief Resolve the archive annotation LLM profile per `接口契约.md §2`. */
export function findValidAnnotationProfile(
  profiles: ApiProfileView[],
  preferredId: string | null,
): ApiProfileView | null {
  if (preferredId !== null) {
    return profiles.find((profile) => profile.id === preferredId && !profile.keyDecryptFailed) ?? null;
  }
  return profiles.find((profile) => !profile.keyDecryptFailed) ?? null;
}

/** @brief Global Zustand store synchronized from Rust events (`state:*`) and bootstrap. */
export const useAppStore = create<AppStoreState>((set) => ({
  ready: false,
  config: null,
  pets: [],
  petState: "idle",
  history: [],
  historyLoading: false,
  setBootstrap: (payload) => {
    applyTheme(payload.config.theme);
    set({
      ready: true,
      config: payload.config,
      pets: payload.pets,
      petState: payload.petState,
    });
  },
  applyConfigUpdated: (payload) => {
    applyTheme(payload.config.theme);
    set({
      ready: true,
      config: payload.config,
      pets: payload.pets,
    });
  },
  setConfigView: (config) => {
    applyTheme(config.theme);
    set({ config });
  },
  setPetState: (petState) => set({ petState }),
  setHistory: (entries) => set({ history: entries.slice(0, MAX_HISTORY_ITEMS) }),
  prependHistory: (entry) =>
    set((state) => {
      const deduped = state.history.filter((item) => item.id !== entry.id);
      return { history: [entry, ...deduped].slice(0, MAX_HISTORY_ITEMS) };
    }),
  setHistoryLoading: (historyLoading) => set({ historyLoading }),
}));
