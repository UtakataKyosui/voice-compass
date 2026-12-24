/** ファイルの選択で見せる種類。 */
interface FileFilter {
  name: string;
  extensions: string[];
}

/** 環境（デスクトップ版か Web 版）で使える機能。使えないものは画面に出さない。 */
interface Capabilities {
  /**
   * 変換の出力の渡し方。`path` は先に選んだ保存先に書く。`download` は完了した後に、画面で試聴して
   * 保存する。
   */
  output: "path" | "download";
  /** 利用者の preset を保存、編集、削除できる。 */
  presetEditing: boolean;
  /** デバイスと診断の Settings 画面がある。 */
  settings: boolean;
}

/** 画面で試聴して保存できる、完了した変換の出力。 */
export interface RenderedFile {
  /** この画面の中だけで有効な URL。 */
  url: string;
  /** 保存するときの名前。 */
  name: string;
  /** 利用者が保存を始めたことを知らせる。 */
  onSave: () => void;
}

/**
 * 画面が環境に頼むことの全部。デスクトップ版は `desktop.ts`、Web 版は `web.ts` が実装し、どちらを
 * 使うかはビルドの mode で決まる（`vite.config.ts`、e08-web-render の D6）。
 */
export interface Platform {
  capabilities: Capabilities;
  /** command を呼ぶ。失敗の値は呼び出し側が `toIpcError` でそろえる。 */
  invoke: (command: string, args: Record<string, unknown>) => Promise<unknown>;
  /** event を購読し、解除する関数を返す。 */
  listen: (event: string, handler: (payload: unknown) => void) => Promise<() => void>;
  /** 読むファイルを選ぶ。選ばなければ `null`。 */
  openFile: (filters: FileFilter[]) => Promise<string | null>;
  /** 保存先を選ぶ。選ばなければ `null`。 */
  saveFile: (filters: FileFilter[]) => Promise<string | null>;
  /** 変換に必要な機能がないときの理由。あれば `null`。 */
  unsupportedReason: () => string | null;
  /** `output` が `download` のときの、完了した job の出力。なければ `null`。 */
  renderedFile: (jobId: number) => RenderedFile | null;
}
