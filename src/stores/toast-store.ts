import { create } from "zustand";

export type ToastTone = "default" | "success" | "warning" | "error";

export interface Toast {
  id: number;
  title: string;
  description?: string;
  tone: ToastTone;
}

interface ToastState {
  toasts: Toast[];
  push: (toast: Omit<Toast, "id" | "tone"> & { tone?: ToastTone }) => number;
  dismiss: (id: number) => void;
}

let nextId = 1;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

export const useToastStore = create<ToastState>()((set, get) => ({
  toasts: [],
  push: ({ title, description, tone = "default" }) => {
    const id = nextId++;
    set({ toasts: [...get().toasts, { id, title, description, tone }] });
    const timer = setTimeout(() => {
      get().dismiss(id);
    }, tone === "error" ? 7000 : 4000);
    timers.set(id, timer);
    return id;
  },
  dismiss: (id) => {
    const timer = timers.get(id);
    if (timer) clearTimeout(timer);
    timers.delete(id);
    set({ toasts: get().toasts.filter((toast) => toast.id !== id) });
  },
}));

export function toast(input: {
  title: string;
  description?: string;
  tone?: ToastTone;
}): number {
  return useToastStore.getState().push(input);
}
