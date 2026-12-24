/** ファイルの選択で見せる種類。 */
interface FileFilter {
  name: string;
  extensions: string[];
}

/** 環境（デスクトップ版か Web 版）で使える機能。使えないものは画面に出さない。 */
interface Capabilities {
  /** WAV と軌跡のファイルを選び、変換して保存できる。 */
  files: boolean;
  /** 利用者の preset を保存、編集、削除できる。 */
  presetEditing: boolean;
  /** デバイスと診断の Settings 画面がある。 */
  settings: boolean;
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
}
