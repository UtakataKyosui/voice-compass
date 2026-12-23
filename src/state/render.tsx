import { createContext, type ReactNode, use, useEffect, useState } from "react";
import { call, subscribe, toIpcError } from "@/ipc/client";
import {
  type IpcError,
  type Placement,
  type RenderProgressEvent,
  SCHEMA_VERSION,
  type Tone,
} from "@/ipc/types";
import { newTemplate, type Template } from "@/templates";

/** File 画面の指定。画面を切り替えても消えないように App 側で持つ。 */
export interface RenderForm {
  input: string;
  output: string;
  mode: "fixed" | "trajectory" | "template";
  trajectoryPath: string;
  template: Template;
  overwrite: boolean;
  useTone: boolean;
}

const INITIAL_FORM: RenderForm = {
  input: "",
  output: "",
  mode: "fixed",
  trajectoryPath: "",
  template: newTemplate("left_to_right"),
  overwrite: false,
  useTone: true,
};

interface Render {
  form: RenderForm;
  update: (change: Partial<RenderForm>) => void;
  /** 直近の job。`null` はまだ始めていない（Idle）。 */
  job: RenderProgressEvent | null;
  /** 開始を頼んでいる間と、実行中は `true`。 */
  busy: boolean;
  /** 開始と取消の呼び出しの失敗。 */
  error: IpcError | null;
  start: (placement: Placement, tone: Tone | null) => Promise<void>;
  cancel: () => Promise<void>;
  /** 完了した job の出力を Finder で表示する。 */
  reveal: () => Promise<void>;
}

const RenderContext = createContext<Render | null>(null);

export function RenderProvider({ children }: { children: ReactNode }) {
  const [form, setForm] = useState(INITIAL_FORM);
  const [job, setJob] = useState<RenderProgressEvent | null>(null);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);

  useEffect(() => subscribe("render_progress", setJob), []);

  async function start(placement: Placement, tone: Tone | null) {
    setStarting(true);
    setError(null);
    setJob(null);
    try {
      const { input, output, overwrite } = form;
      const { job_id } = await call("start_render", {
        schema_version: SCHEMA_VERSION,
        input,
        output,
        placement,
        overwrite,
        tone,
      });
      // 短い入力では、呼び出しが返る前に event が届くことがある。
      setJob((current) =>
        current?.job_id === job_id
          ? current
          : {
              schema_version: SCHEMA_VERSION,
              job_id,
              state: "running",
              processed_frames: 0,
              total_frames: 0,
              error: null,
            },
      );
    } catch (failure) {
      setError(toIpcError(failure));
    } finally {
      setStarting(false);
    }
  }

  /** 直近の job への操作。 */
  async function onJob(command: "cancel_render" | "reveal_output") {
    if (!job) {
      return;
    }
    setError(null);
    try {
      await call(command, { schema_version: SCHEMA_VERSION, job_id: job.job_id });
    } catch (failure) {
      setError(toIpcError(failure));
    }
  }

  const value: Render = {
    form,
    update: (change) => setForm((current) => ({ ...current, ...change })),
    job,
    busy: starting || job?.state === "running",
    error,
    start,
    cancel: () => onJob("cancel_render"),
    reveal: () => onJob("reveal_output"),
  };

  return <RenderContext value={value}>{children}</RenderContext>;
}

export function useRender(): Render {
  const render = use(RenderContext);
  if (!render) {
    throw new Error("RenderProvider の内側で使ってください");
  }
  return render;
}
